//! --log writes one numeric row per second of a session, in the order below.
//! mic blocks (20 ms), peak (0..32768), voice RTP sent, missed ticks, dropped mic
//! blocks, pictures sent, skipped, last frame bytes, video payload bytes/s,
//! cumulative remote loss (audio, video), RTT ms, audio RTP received,
//! peer state (1 new, 2 connecting, 3 connected, 4 disconnected, 5 failed, 6 closed),
//! GCC estimate and video target (bit/s), video packets delayed, smoothed voice loss (%).
//! -1 means unavailable.
use crate::{State, peer::Peer};
use rtc::rtcp::reception_report::ReceptionReport;
use rtc::rtp_transceiver::rtp_sender::RtpCodecKind;
use std::{
    sync::{
        Arc,
        atomic::{AtomicI32, AtomicU32, AtomicU64, Ordering::Relaxed},
    },
    time::{Duration, Instant},
};
use tokio::{sync::watch, time};
use webrtc::peer_connection::{RTCStatsReportEntry, StatsSelector};

#[derive(Default)]
pub struct Counters {
    pub voice_ssrc: AtomicU32,
    pub video_ssrc: AtomicU32,
    loss: [AtomicI32; 2],
    rtt: AtomicI32,
    voice_loss: AtomicI32,
    pub mic: AtomicU64,
    pub peak: AtomicU64,
    pub missed: AtomicU64,
    pub dropped: AtomicU64,
    pub pictures: AtomicU64,
    pub skipped: AtomicU64,
    pub size: AtomicU64,
    pub estimate: std::sync::Mutex<Option<(Instant, u32)>>,
    pub rate: AtomicU32,
    pub waited: AtomicU64,
}

impl Counters {
    // rtc 0.21 records zero RTT for every receiver report. RFC 3550 uses
    // compact NTP units and subtracts the time the peer held our report.
    pub fn feedback(&self, report: &ReceptionReport, now: u32) {
        let video = report.ssrc == self.video_ssrc.load(Relaxed);
        if !video && report.ssrc != self.voice_ssrc.load(Relaxed) {
            return;
        }
        // Reserve zero for "no report yet".
        self.loss[usize::from(video)].store(report.total_lost as i32 + 1, Relaxed);
        if !video {
            // RTCP loss is in 256ths. Smooth in basis points before rounding for Opus.
            let sample = i32::from(report.fraction_lost) * 10000 / 256;
            let previous = self.voice_loss.load(Relaxed) - 1;
            let loss = if previous < 0 {
                sample
            } else {
                (previous * 3 + sample + 2) / 4
            };
            self.voice_loss.store(loss + 1, Relaxed);
        }
        if report.last_sender_report != 0 {
            let ticks = now
                .wrapping_sub(report.last_sender_report)
                .wrapping_sub(report.delay);
            if ticks < 60 * 65536 {
                self.rtt.store(
                    ((u64::from(ticks) * 1000 + 32768) / 65536) as i32 + 1,
                    Relaxed,
                );
            }
        }
    }
    pub fn voice_loss(&self) -> Option<i32> {
        let loss = self.voice_loss.load(Relaxed) - 1;
        (loss >= 0).then_some((loss + 50) / 100)
    }
    pub async fn run(self: Arc<Self>, pc: Peer, state: watch::Receiver<State>) {
        let mut previous = [0; 3];
        let mut clock = time::interval(Duration::from_secs(1));
        clock.set_missed_tick_behavior(time::MissedTickBehavior::Skip);
        clock.tick().await;
        loop {
            clock.tick().await;
            let mut totals = [0; 3];
            let rtt = self.rtt.load(Relaxed) - 1;
            let stats = pc.get_stats(Instant::now(), StatsSelector::None).await;
            for entry in stats.iter() {
                match entry {
                    RTCStatsReportEntry::OutboundRtp(s) => {
                        let tx = &s.sent_rtp_stream_stats;
                        if tx.rtp_stream_stats.kind == RtpCodecKind::Video {
                            totals[1] += tx.bytes_sent;
                        } else if tx.rtp_stream_stats.ssrc == self.voice_ssrc.load(Relaxed) {
                            totals[0] += tx.packets_sent;
                        }
                    }
                    RTCStatsReportEntry::InboundRtp(s)
                        if s.received_rtp_stream_stats.rtp_stream_stats.kind
                            == RtpCodecKind::Audio =>
                    {
                        totals[2] += s.received_rtp_stream_stats.packets_received;
                    }
                    _ => {}
                }
            }
            let [sent, bytes, received] =
                std::array::from_fn(|i| totals[i].saturating_sub(previous[i]));
            previous = totals;
            let take = |n: &AtomicU64| n.swap(0, Relaxed);
            let row = format!(
                "{} {} {sent} {} {} {} {} {} {bytes} {} {} {rtt} {received} {} {} {} {} {}",
                take(&self.mic),
                take(&self.peak),
                take(&self.missed),
                take(&self.dropped),
                take(&self.pictures),
                take(&self.skipped),
                self.size.load(Relaxed),
                self.loss[0].load(Relaxed) - 1,
                self.loss[1].load(Relaxed) - 1,
                *state.borrow() as u8,
                crate::rate::recent(*self.estimate.lock().expect("estimate"), Instant::now())
                    .map_or(-1, i64::from),
                self.rate.load(Relaxed),
                take(&self.waited),
                self.voice_loss().unwrap_or(-1),
            );
            othersky_core::log::line(|| row);
        }
    }
}

#[test]
fn opus_loss_uses_only_reports_for_the_active_voice_track() {
    let counters = Counters::default();
    counters.voice_ssrc.store(4, Relaxed);
    counters.video_ssrc.store(5, Relaxed);
    let report = |ssrc, fraction_lost| {
        counters.feedback(
            &ReceptionReport {
                ssrc,
                fraction_lost,
                ..Default::default()
            },
            0,
        )
    };
    report(5, 128);
    report(3, 64);
    assert_eq!(counters.voice_loss(), None);
    report(4, 32);
    assert_eq!(counters.voice_loss(), Some(13));
    report(4, 0);
    assert_eq!(counters.voice_loss(), Some(9));
}
