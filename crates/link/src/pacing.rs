use crate::{
    log::Counters,
    rate::{Budget, START, pace, recent},
};
use rtc::rtcp::payload_feedbacks::receiver_estimated_maximum_bitrate::ReceiverEstimatedMaximumBitrate;
use rtc::{
    interceptor::{Interceptor, PacerBuilder, PacerInterceptor, Packet, StreamInfo, TaggedPacket},
    rtcp::{receiver_report::ReceiverReport, sender_report::SenderReport},
    sansio::Protocol,
    shared::{error::Error, time::SystemInstant},
};
use std::sync::atomic::Ordering::Relaxed;
use std::{collections::VecDeque, sync::Arc, time::Instant};

pub const OPUS: u8 = 111;

pub struct Pacing {
    audio: VecDeque<TaggedPacket>,
    video: PacerInterceptor,
    budget: Budget,
    clock: SystemInstant,
    log: Arc<Counters>,
}

impl Pacing {
    pub fn new(log: Arc<Counters>) -> Self {
        log.rate.store(START, Relaxed);
        Self {
            budget: Budget::default(),
            audio: VecDeque::new(),
            video: PacerBuilder::new()
                .with_target_bitrate(f64::from(pace(START)))
                .with_burst_bits(24_000.)
                .build(),
            clock: SystemInstant::now(Instant::now()),
            log,
        }
    }
}

impl Protocol<TaggedPacket, TaggedPacket, ()> for Pacing {
    type Rout = TaggedPacket;
    type Wout = TaggedPacket;
    type Eout = ();
    type Error = Error;
    type Time = Instant;

    fn handle_write(&mut self, msg: TaggedPacket) -> Result<(), Error> {
        if matches!(&msg.message.packet, Packet::Rtp(p) if p.header.payload_type == OPUS) {
            self.audio.push_back(msg);
            Ok(())
        } else {
            let now = msg.now;
            let is_rtp = matches!(msg.message.packet, Packet::Rtp(_));
            self.video.handle_write(msg)?;
            // Spend available tokens immediately. Anything still queued must wait.
            self.video.handle_timeout(now)?;
            if is_rtp && self.video.queued() != 0 {
                self.log.waited.fetch_add(1, Relaxed);
            }
            Ok(())
        }
    }
    fn poll_write(&mut self) -> Option<TaggedPacket> {
        self.audio.pop_front().or_else(|| self.video.poll_write())
    }
    fn poll_timeout(&mut self) -> Option<Instant> {
        self.video.poll_timeout()
    }
    fn handle_timeout(&mut self, now: Instant) -> Result<(), Error> {
        self.video.handle_timeout(now)
    }
    fn handle_read(&mut self, msg: TaggedPacket) -> Result<(), Error> {
        let now = msg.now;
        if let Packet::Rtcp(packets) = &msg.message.packet {
            let video = self.log.video_ssrc.load(Relaxed);
            for packet in packets {
                let packet = packet.as_any();
                if let Some(remb) = packet.downcast_ref::<ReceiverEstimatedMaximumBitrate>()
                    && remb.ssrcs.contains(&video)
                {
                    self.budget.receiver_limit(now, remb.bitrate as u32);
                }
                let reports = if let Some(rr) = packet.downcast_ref::<ReceiverReport>() {
                    &rr.reports
                } else if let Some(sr) = packet.downcast_ref::<SenderReport>() {
                    &sr.reports
                } else {
                    continue;
                };
                for report in reports {
                    if report.ssrc == video {
                        self.budget.loss(report.fraction_lost);
                    }
                    self.log
                        .feedback(report, (self.clock.ntp(msg.now) >> 16) as u32);
                }
            }
            self.video.handle_read(msg)?;
            // rtc passes the whole-link estimate to the pacer. Audio bypasses
            // this queue, so only the video share belongs here.
            let estimate = recent(*self.log.estimate.lock().expect("estimate"), now);
            let rate = self.budget.video(now, estimate);
            self.log.rate.store(rate, Relaxed);
            self.video
                .pacer_mut()
                .set_target_bitrate(f64::from(pace(rate)));
            return Ok(());
        }
        self.video.handle_read(msg)
    }
    fn poll_read(&mut self) -> Option<TaggedPacket> {
        self.video.poll_read()
    }
}
impl Interceptor for Pacing {
    fn bind_local_stream(&mut self, _: &StreamInfo) {}
    fn unbind_local_stream(&mut self, _: &StreamInfo) {}
    fn bind_remote_stream(&mut self, _: &StreamInfo) {}
    fn unbind_remote_stream(&mut self, _: &StreamInfo) {}
}

#[test]
fn audio_passes_a_queued_key_frame() -> Result<(), Error> {
    let mut pacing = Pacing::new(Arc::default());
    let now = Instant::now();
    let packet = |pt| {
        let mut p = rtc::rtp::Packet::default();
        p.header.payload_type = pt;
        p.payload = bytes::Bytes::from_static(&[0; 1100]);
        TaggedPacket {
            now,
            transport: Default::default(),
            message: Packet::Rtp(p).into(),
        }
    };
    for _ in 0..30 {
        pacing.handle_write(packet(102))?;
    }
    pacing.handle_timeout(now)?;
    assert_eq!(pacing.log.waited.load(Relaxed), 28);
    pacing.handle_write(packet(OPUS))?;
    assert!(
        matches!(pacing.poll_write().unwrap().message.packet, Packet::Rtp(p) if p.header.payload_type == OPUS)
    );
    assert_eq!(std::iter::from_fn(|| pacing.poll_write()).count(), 2);
    assert!(pacing.poll_timeout().unwrap() > now);
    Ok(())
}

#[test]
fn video_pacing_tracks_the_encoder_budget_down_and_up() -> Result<(), Error> {
    let mut pacing = Pacing::new(Arc::default());
    let now = Instant::now();
    for (estimate, target) in [(678_000, 500_000), (5_628_000, 5_000_000)] {
        *pacing.log.estimate.lock().unwrap() = Some((now, estimate));
        pacing.handle_read(TaggedPacket {
            now,
            transport: Default::default(),
            message: Packet::Rtcp(Vec::new()).into(),
        })?;
        assert_eq!(pacing.log.rate.load(Relaxed), target);
        assert_eq!(
            pacing.video.pacer().target_bitrate(),
            f64::from(pace(target))
        );
    }
    Ok(())
}
