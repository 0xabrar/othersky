use anyhow::{Result, anyhow, ensure};
use bytes::Bytes;
use rtc::{
    data_channel::RTCDataChannelInit,
    media_stream::MediaStreamTrack,
    rtp::{
        packetizer::{Packetizer, new_packetizer},
        sequence::new_random_sequencer,
    },
    rtp_transceiver::{
        RTCRtpTransceiverDirection as Direction, RTCRtpTransceiverInit,
        rtp_sender::{
            RTCRtpCodec, RTCRtpCodecParameters, RTCRtpCodingParameters, RTCRtpEncodingParameters,
            RtpCodecKind,
        },
    },
};
use std::{
    hash::{BuildHasher, RandomState},
    sync::Arc,
    time::Instant,
};
use tokio::sync::{mpsc, watch};
use webrtc::{
    data_channel::DataChannel,
    media_stream::{
        track_local::{TrackLocal, static_rtp::TrackLocalStaticRTP},
        track_remote::TrackRemote,
    },
    peer_connection::{
        MediaEngine, PeerConnection, PeerConnectionBuilder, PeerConnectionEventHandler,
        RTCIceGatheringState, RTCPeerConnectionState, Registry, SettingEngineBuilder,
        StatsSelector, register_default_interceptors,
    },
};

pub type Peer = Arc<dyn PeerConnection>;
pub type Remote = Arc<dyn TrackRemote>;

pub struct Events {
    pub state: watch::Sender<RTCPeerConnectionState>,
    pub log: Arc<crate::log::Counters>,
    gathered: watch::Sender<bool>,
    tracks: mpsc::Sender<Remote>,
}

#[async_trait::async_trait]
impl PeerConnectionEventHandler for Events {
    async fn on_connection_state_change(&self, state: RTCPeerConnectionState) {
        self.state.send_replace(state);
    }
    async fn on_ice_gathering_state_change(&self, state: RTCIceGatheringState) {
        self.gathered
            .send_replace(state == RTCIceGatheringState::Complete);
    }
    async fn on_track(&self, track: Remote) {
        let _ = self.tracks.try_send(track);
    }
}

impl Events {
    pub async fn description(&self, pc: &Peer) -> Result<String> {
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            let mut rx = self.gathered.subscribe();
            let _ = rx.wait_for(|ready| *ready).await;
        })
        .await
        .map_err(|_| anyhow!("ICE gathering timed out"))?;
        pc.local_description()
            .await
            .map(|d| d.sdp)
            .ok_or_else(|| anyhow!("Missing local description"))
    }
}

#[derive(Clone, Copy)]
pub enum Media {
    Voice,
    Desktop,
    Screen,
}
impl Media {
    fn params(self) -> (RtpCodecKind, u8, RTCRtpCodec) {
        match self {
            Self::Screen => (
                RtpCodecKind::Video,
                102,
                RTCRtpCodec {
                    mime_type: "video/H264".into(),
                    clock_rate: 90_000,
                    sdp_fmtp_line:
                        "level-asymmetry-allowed=1;packetization-mode=1;profile-level-id=42e01f"
                            .into(),
                    ..Default::default()
                },
            ),
            _ => (
                RtpCodecKind::Audio,
                crate::pacing::OPUS,
                RTCRtpCodec {
                    mime_type: "audio/opus".into(),
                    channels: 2,
                    clock_rate: 48_000,
                    sdp_fmtp_line: "minptime=10;useinbandfec=1".into(),
                    ..Default::default()
                },
            ),
        }
    }
}

pub async fn connect(
    udp: Vec<String>,
    tcp: Vec<String>,
) -> Result<(Peer, Arc<Events>, mpsc::Receiver<Remote>)> {
    #[allow(deprecated, reason = "The workspace selects ring for WebRTC")]
    let _ = rustls::crypto::ring::default_provider().install_default();
    let (tracks, rx) = mpsc::channel(4);
    let events = Arc::new(Events {
        state: watch::Sender::new(RTCPeerConnectionState::New),
        log: Arc::default(),
        gathered: watch::Sender::new(false),
        tracks,
    });
    let mut media = MediaEngine::default();
    for (kind, payload_type, rtp_codec) in [Media::Voice.params(), Media::Screen.params()] {
        media.register_codec(
            RTCRtpCodecParameters {
                payload_type,
                rtp_codec,
            },
            kind,
        )?;
    }
    use rtc::interceptor::{CongestionControlBuilder, Slot, TwccSenderBuilder};
    media.register_feedback(
        rtc::rtp_transceiver::rtp_sender::RTCPFeedback {
            typ: "goog-remb".into(),
            parameter: String::new(),
        },
        RtpCodecKind::Video,
    );
    // The defaults already advertise TWCC and report arrivals. Number packets
    // after our voice-first pacer and let rtc match feedback to departures.
    let registry = register_default_interceptors(Registry::new(), &mut media)?
        .with(Slot::TwccSender, TwccSenderBuilder::new().build())
        .with(
            Slot::CongestionControl,
            CongestionControlBuilder::new(crate::rate::Estimator::new(events.log.clone())).build(),
        )
        .with(Slot::Pacer, crate::pacing::Pacing::new(events.log.clone()));
    // Only pooled drivers guarantee shutdown on Drop, including cancelled setup.
    let pc = PeerConnectionBuilder::new()
        .with_dedicated_reactor_pool_size(1)
        .with_handler(events.clone())
        .with_setting_engine(
            SettingEngineBuilder::new()
                .with_include_loopback_candidate(
                    udp.iter()
                        .chain(&tcp)
                        .any(|addr| addr.starts_with("127.0.0.1:")),
                )
                .build(),
        )
        .with_media_engine(media)
        .with_interceptor_registry(registry)
        .with_udp_addrs(udp)
        // Some answers are reachable only by dialing their passive ICE-TCP candidates.
        .with_tcp_addrs(tcp)
        .build()
        .await?;
    Ok((Arc::new(pc), events, rx))
}

pub async fn channel(pc: &Peer) -> Result<Arc<dyn DataChannel>> {
    Ok(pc
        .create_data_channel(
            "",
            Some(RTCDataChannelInit {
                negotiated: Some(0),
                ordered: true,
                ..Default::default()
            }),
        )
        .await?)
}

pub struct Stream {
    track: Arc<TrackLocalStaticRTP>,
    pub ssrc: u32,
    packetizer: Box<dyn Packetizer>,
}
impl Stream {
    pub async fn add(pc: &Peer, media: Media) -> Result<Self> {
        let (name, stream, direction) = match media {
            Media::Voice => ("audio", "othersky", Direction::Sendrecv),
            Media::Desktop => ("system-audio", "desktop", Direction::Sendonly),
            Media::Screen => ("screen", "othersky", Direction::Sendonly),
        };
        let (kind, pt, codec) = media.params();
        let ssrc = RandomState::new().hash_one(name) as u32;
        let packetizer = Box::new(new_packetizer(
            Instant::now(),
            1200,
            pt,
            ssrc,
            codec.payloader()?,
            Box::new(new_random_sequencer()),
            codec.clock_rate,
        ));
        let encoding = RTCRtpEncodingParameters {
            codec,
            rtp_coding_parameters: RTCRtpCodingParameters {
                ssrc: Some(ssrc),
                ..Default::default()
            },
            ..Default::default()
        };
        let track = Arc::new(TrackLocalStaticRTP::new(MediaStreamTrack::new(
            stream.into(),
            name.into(),
            name.into(),
            kind,
            vec![encoding],
        )));
        pc.add_transceiver_from_track(
            track.clone(),
            Some(RTCRtpTransceiverInit {
                direction,
                streams: vec![],
                send_encodings: vec![],
            }),
        )
        .await?;
        Ok(Self {
            track,
            ssrc,
            packetizer,
        })
    }
    pub async fn write(&mut self, data: Bytes, ticks: u32) -> Result<u64> {
        let packets = self.packetizer.packetize(Instant::now(), &data, ticks)?;
        ensure!(!packets.is_empty(), "Empty media frame");
        let count = packets.len();
        for packet in packets {
            self.track.write_rtp(packet).await?;
        }
        Ok(count as u64)
    }
    // Default interceptors consume inbound RTCP. The driver records feedback before that point.
    pub async fn stats(&self, pc: &Peer) -> VideoStats {
        let report = pc.get_stats(Instant::now(), StatsSelector::None).await;
        let mut stats = VideoStats::default();
        for entry in report.iter() {
            use webrtc::peer_connection::RTCStatsReportEntry::*;
            match entry {
                OutboundRtp(s) if s.sent_rtp_stream_stats.rtp_stream_stats.ssrc == self.ssrc => {
                    stats.sent = s.sent_rtp_stream_stats.packets_sent;
                    stats.requests = [s.pli_count, s.fir_count, s.nack_count];
                }
                RemoteInboundRtp(s)
                    if s.received_rtp_stream_stats.rtp_stream_stats.ssrc == self.ssrc =>
                {
                    stats.lost = s.received_rtp_stream_stats.packets_lost;
                }
                _ => {}
            }
        }
        stats
    }
}

#[derive(Default)]
pub struct VideoStats {
    pub sent: u64,
    pub requests: [u32; 3],
    pub lost: i64,
}
