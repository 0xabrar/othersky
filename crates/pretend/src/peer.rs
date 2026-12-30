use anyhow::{Context, Result, ensure};
use openh264::{decoder::Decoder, formats::YUVSource};
use rtc::{
    media::Sample,
    media_stream::MediaStreamTrack,
    peer_connection::configuration::media_engine::{MIME_TYPE_H264, MIME_TYPE_OPUS, MediaEngine},
    rtp::{codec::h264::H264Packet, packetizer::Depacketizer},
    rtp_transceiver::rtp_sender::{
        RTCRtpCodec, RTCRtpCodecParameters, RTCRtpCodingParameters, RTCRtpEncodingParameters,
        RtpCodecKind,
    },
};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::{
    sync::{Notify, watch},
    time::{sleep, timeout},
};
use webrtc::{
    data_channel::{DataChannel, RTCDataChannelInit},
    media_stream::{
        track_local::static_sample::TrackLocalStaticSample,
        track_remote::{TrackRemote, TrackRemoteEvent},
    },
    peer_connection::{
        PeerConnection, PeerConnectionBuilder, PeerConnectionEventHandler, RTCIceGatheringState,
        RTCSessionDescription,
    },
    rtp_transceiver::RtpSender,
};

#[derive(Default)]
pub struct Media {
    pub live: std::sync::OnceLock<Arc<crate::live::Times>>,
    gathered: Notify,
    pub frames: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    pub picture: watch::Sender<Option<Arc<Frame>>>,
    pub sound: watch::Sender<usize>,
}
pub struct Frame {
    pub width: usize,
    pub rgb: Vec<u8>,
}
impl Frame {
    // Inkscape starts moving the object only after crossing its drag threshold.
    // Find the bottom-right handle in the canvas, away from the palette and sidebar.
    pub fn rectangle_handle(&self) -> Option<(usize, usize)> {
        let red = |x, y| self.matches(x, y, [255, 0, 0]);
        let right = (400..735).rev().find(|&x| (280..445).any(|y| red(x, y)))?;
        let bottom = (280..445).rev().find(|&y| (400..735).any(|x| red(x, y)))?;
        Some((right + 10, bottom + 10))
    }

    pub fn matches(&self, x: usize, y: usize, colour: [u8; 3]) -> bool {
        let i = 3 * (y * self.width + x);
        x < self.width
            && self
                .rgb
                .get(i..i + 3)
                .is_some_and(|p| p.iter().zip(colour).all(|(a, b)| a.abs_diff(b) < 35))
    }
}

#[async_trait::async_trait]
impl PeerConnectionEventHandler for Media {
    async fn on_ice_gathering_state_change(&self, state: RTCIceGatheringState) {
        if state == RTCIceGatheringState::Complete {
            self.gathered.notify_one()
        }
    }
    async fn on_track(&self, track: Arc<dyn TrackRemote>) {
        let picture = self.picture.clone();
        let frames = self.frames.clone();
        let sound = self.sound.clone();
        let live = self.live.get().cloned();
        tokio::spawn(async move {
            if track.kind().await == RtpCodecKind::Video {
                let _ = video(track, picture, frames, live).await;
            } else if let Ok(mut decoder) = opus::Decoder::new(48000, opus::Channels::Mono) {
                let mut pcm = [0; 5760];
                while let Some(event) = track.poll().await {
                    if let TrackRemoteEvent::OnRtpPacket(packet) = event
                        && let Ok(n) = decoder.decode(&packet.payload, &mut pcm, false)
                    {
                        if let Some(t) = &live {
                            t.sound(n);
                        }
                        sound.send_modify(|total| *total += n);
                    }
                }
            }
        });
    }
}

async fn video(
    track: Arc<dyn TrackRemote>,
    pictures: watch::Sender<Option<Arc<Frame>>>,
    frames: Arc<std::sync::atomic::AtomicUsize>,
    live: Option<Arc<crate::live::Times>>,
) -> Result<()> {
    let mut decoder = Decoder::new()?;
    let mut h264 = H264Packet::default();
    let mut data = Vec::new();
    while let Some(event) = track.poll().await {
        let TrackRemoteEvent::OnRtpPacket(packet) = event else {
            continue;
        };
        data.extend_from_slice(&h264.depacketize(&packet.payload)?);
        ensure!(data.len() < 16 * 1024 * 1024);
        if packet.header.marker {
            if let Some(frame) = decoder.decode(&data)? {
                let (width, height) = frame.dimensions();
                let mut rgb = vec![0; 3 * width * height];
                frame.write_rgb8(&mut rgb);
                if let Some(t) = &live {
                    t.frame(width, height, &rgb);
                }
                frames.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                pictures.send_replace(Some(Arc::new(Frame { width, rgb })));
            }
            data.clear();
        }
    }
    Ok(())
}

pub struct Sender {
    track: Arc<TrackLocalStaticSample>,
    sender: Arc<dyn RtpSender>,
    ssrc: u32,
}
impl Sender {
    pub async fn write(&self, bytes: Vec<u8>, duration: Duration) -> Result<()> {
        let params = self.sender.get_parameters().await?;
        let pt = params
            .rtp_parameters
            .codecs
            .first()
            .context("No codec")?
            .payload_type;
        self.track
            .sample_writer(self.ssrc, pt)
            .write_sample(&Sample {
                data: bytes.into(),
                duration,
                ..Sample::new(Instant::now())
            })
            .await?;
        Ok(())
    }
    pub async fn speak(&self) -> Result<()> {
        // espeak-ng writes mono PCM at 22050 Hz. Keep it off the audio device.
        let wav = std::process::Command::new("espeak-ng")
            .args(["--stdout", "Ready"])
            .output()?;
        ensure!(wav.status.success() && wav.stdout.len() > 44);
        let mut encoder = opus::Encoder::new(48000, opus::Channels::Mono, opus::Application::Voip)?;
        for chunk in wav.stdout[44..].as_chunks::<882>().0 {
            let pcm: [i16; 960] = std::array::from_fn(|i| {
                let j = i * 441 / 960 * 2;
                i16::from_le_bytes([chunk[j], chunk[j + 1]])
            });
            let duration = Duration::from_millis(20);
            self.write(encoder.encode_vec(&pcm, 1500)?, duration)
                .await?;
            sleep(duration).await;
        }
        Ok(())
    }
}

fn codec(kind: RtpCodecKind) -> RTCRtpCodecParameters {
    let audio = kind == RtpCodecKind::Audio;
    RTCRtpCodecParameters {
        rtp_codec: RTCRtpCodec {
            mime_type: if audio {
                MIME_TYPE_OPUS
            } else {
                MIME_TYPE_H264
            }
            .into(),
            channels: if audio { 2 } else { 0 },
            clock_rate: if audio { 48000 } else { 90000 },
            sdp_fmtp_line: if audio {
                ""
            } else {
                "level-asymmetry-allowed=1;packetization-mode=1;profile-level-id=42e01f"
            }
            .into(),
            ..Default::default()
        },
        payload_type: if audio { 111 } else { 102 },
    }
}

pub struct Peer {
    pub pc: Arc<dyn PeerConnection>,
    pub dc: Arc<dyn DataChannel>,
    pub media: Arc<Media>,
}
impl Peer {
    pub async fn new() -> Result<Self> {
        let media = Arc::new(Media::default());
        let mut engine = MediaEngine::default();
        for kind in [RtpCodecKind::Audio, RtpCodecKind::Video] {
            engine.register_codec(codec(kind), kind)?;
        }
        let pc = Arc::new(
            PeerConnectionBuilder::new()
                .with_handler(media.clone())
                .with_runtime(webrtc::runtime::default_runtime().context("No runtime")?)
                .with_media_engine(engine)
                .with_udp_addrs(vec!["127.0.0.1:0".to_string()])
                .build()
                .await?,
        );
        let dc = pc
            .create_data_channel(
                "events",
                Some(RTCDataChannelInit {
                    negotiated: Some(0),
                    ordered: true,
                    ..Default::default()
                }),
            )
            .await?;
        Ok(Self { pc, dc, media })
    }
    pub async fn add(&self, kind: RtpCodecKind, ssrc: u32) -> Result<Sender> {
        let track = Arc::new(TrackLocalStaticSample::new(
            Instant::now(),
            MediaStreamTrack::new(
                "local".into(),
                format!("track-{ssrc}"),
                "test".into(),
                kind,
                vec![RTCRtpEncodingParameters {
                    rtp_coding_parameters: RTCRtpCodingParameters {
                        ssrc: Some(ssrc),
                        ..Default::default()
                    },
                    codec: codec(kind).rtp_codec,
                    ..Default::default()
                }],
            ),
        )?);
        let sender = self.pc.add_track(track.clone()).await?;
        Ok(Sender {
            track,
            sender,
            ssrc,
        })
    }
    pub async fn gather(&self, description: RTCSessionDescription) -> Result<String> {
        self.pc.set_local_description(description).await?;
        timeout(Duration::from_secs(4), self.media.gathered.notified()).await?;
        Ok(self.pc.local_description().await.context("No SDP")?.sdp)
    }
    pub async fn answer(&self, sdp: &str) -> Result<(String, Option<Sender>)> {
        {
            let mut candidates = sdp
                .lines()
                .filter(|l| l.starts_with("a=candidate:"))
                .peekable();
            ensure!(
                candidates.peek().is_some()
                    && candidates.all(|l| l.split_whitespace().nth(4) == Some("127.0.0.1"))
            );
        }
        let audio = if sdp.lines().any(|l| l.starts_with("m=audio ")) {
            Some(self.add(RtpCodecKind::Audio, 701).await?)
        } else {
            None
        };
        self.pc
            .set_remote_description(RTCSessionDescription::offer(sdp.into())?)
            .await?;
        Ok((
            self.gather(self.pc.create_answer(None).await?).await?,
            audio,
        ))
    }
}
