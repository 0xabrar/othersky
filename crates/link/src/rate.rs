use crate::log::Counters;
use rtc::interceptor::{BandwidthEstimator, Gcc, PacketReport};
use std::{
    sync::{Arc, atomic::Ordering::Relaxed},
    time::{Duration, Instant},
};

pub const START: u32 = 3_000_000;
const VOICE: u32 = 128_000;
const FLOOR: u32 = 160_000;
const CEILING: u32 = 8_000_000;

// Leave space for RTP headers and short bursts above the encoder's average.
pub fn pace(video: u32) -> u32 {
    video * 11 / 10
}

pub struct Estimator {
    gcc: Gcc,
    log: Arc<Counters>,
}
impl Estimator {
    pub fn new(log: Arc<Counters>) -> Self {
        Self {
            gcc: Gcc::new(
                f64::from(pace(START) + VOICE),
                f64::from(pace(FLOOR) + VOICE),
                f64::from(pace(CEILING) + VOICE),
            ),
            log,
        }
    }
}

impl BandwidthEstimator for Estimator {
    fn on_reports(&mut self, now: Instant, reports: &[PacketReport]) {
        // An accepted extension alone gives us no estimate. Audio-only feedback
        // also tells us nothing about how the receiver handles a screen burst.
        let video = self.log.video_ssrc.load(Relaxed);
        if reports.iter().any(|r| r.is_twcc && r.ssrc == video) {
            self.gcc.on_reports(now, reports);
            *self.log.estimate.lock().expect("estimate") =
                Some((now, self.gcc.target_bitrate() as u32));
        }
    }
    fn target_bitrate(&self) -> f64 {
        self.gcc.target_bitrate()
    }
}

pub struct Budget {
    fallback: u32,
    clear: u8,
    cap: Option<(Instant, u32)>,
}
impl Default for Budget {
    fn default() -> Self {
        Self {
            fallback: START,
            clear: 0,
            cap: None,
        }
    }
}

pub fn recent(sample: Option<(Instant, u32)>, now: Instant) -> Option<u32> {
    sample
        .filter(|(at, _)| now.saturating_duration_since(*at) <= Duration::from_secs(3))
        .map(|(_, bps)| bps)
}

impl Budget {
    pub fn receiver_limit(&mut self, now: Instant, bps: u32) {
        self.cap = Some((now, bps));
    }
    pub fn loss(&mut self, fraction: u8) {
        // Without arrival timing, use fixed steps. Back off on 5% loss,
        // and wait for three clean intervals before trying the next step.
        if fraction >= 13 {
            self.fallback = (self.fallback / 2).max(FLOOR);
            self.clear = 0;
        } else if fraction <= 2 {
            self.clear += 1;
            if self.clear == 3 {
                self.fallback = (self.fallback * 2).min(START);
                self.clear = 0;
            }
        } else {
            self.clear = 0;
        }
    }
    pub fn video(&self, now: Instant, estimate: Option<u32>) -> u32 {
        let available = |bps: u32| bps.saturating_sub(VOICE) * 10 / 11;
        let mut target = estimate.map(available).unwrap_or(self.fallback);
        if let Some(cap) = recent(self.cap, now) {
            target = target.min(available(cap.min(pace(CEILING) + VOICE)));
        }
        target.clamp(FLOOR, CEILING)
    }
}

#[test]
fn loss_selects_fixed_rates_until_transport_feedback_arrives() {
    let now = Instant::now();
    let mut budget = Budget::default();
    assert_eq!(budget.video(now, None), START);
    budget.loss(15);
    assert_eq!(budget.video(now, None), START / 2);
    for _ in 0..3 {
        budget.loss(0);
    }
    assert_eq!(budget.video(now, None), START);
    budget.receiver_limit(now, 1_000_000);
    assert!(pace(budget.video(now, Some(5_000_000))) + VOICE <= 1_000_000);
    assert_eq!(budget.video(now + Duration::from_secs(4), None), START);
}
