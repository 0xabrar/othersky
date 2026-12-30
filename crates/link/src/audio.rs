use crate::{
    FromLink, State,
    peer::{Remote, Stream},
};
use anyhow::Result;
use bytes::Bytes;
use opus::{Application, Channels, Decoder, Encoder};
use rtc::rtp_transceiver::rtp_sender::RtpCodecKind;
use std::{
    collections::VecDeque,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
    time::Duration,
};
use tokio::{
    sync::{mpsc, watch},
    time::{self, MissedTickBehavior},
};
use webrtc::media_stream::track_remote::TrackRemoteEvent;

const PERIOD: Duration = Duration::from_millis(20);
pub type Block = [i16; 960];
#[derive(Clone, Copy)]
pub enum Route {
    Voice,
    Separate,
    MixPrimary,
    MixSecondary,
}

fn encoder() -> Result<Encoder> {
    let mut enc = Encoder::new(48000, Channels::Mono, Application::Voip)?;
    enc.set_inband_fec(true)?;
    enc.set_packet_loss_perc(3)?;
    Ok(enc)
}

pub async fn transmit(
    (mut primary, mut secondary): (Stream, Option<Stream>),
    voice: Arc<crate::mic::Mic>,
    (mut sound, monitor_enabled): (mpsc::Receiver<Block>, Arc<AtomicBool>),
    routing: watch::Receiver<Route>,
    log: Arc<crate::log::Counters>,
    mut state: watch::Receiver<State>,
    out: mpsc::Sender<FromLink>,
) {
    if state.wait_for(|s| *s == State::Connected).await.is_err() {
        return;
    }
    let mut route = *routing.borrow();
    let result = async {
        let mut loss = 3;
        let mut enc = encoder()?;
        let mut other = if matches!(route, Route::Separate) {
            Some(encoder()?)
        } else {
            None
        };
        let (target, mut desktop_track) = if matches!(route, Route::MixSecondary) {
            (
                secondary
                    .as_mut()
                    .ok_or_else(|| anyhow::anyhow!("Missing audio track"))?,
                None,
            )
        } else {
            (&mut primary, secondary.as_mut())
        };
        log.voice_ssrc.store(target.ssrc, Relaxed);
        let mut clock = time::interval(PERIOD);
        clock.set_missed_tick_behavior(MissedTickBehavior::Skip);
        while !sound.is_closed() {
            let due = clock.tick().await;
            let missed = due.elapsed().as_millis() / PERIOD.as_millis();
            log.missed.fetch_add(missed as u64, Relaxed);
            if *state.borrow() != State::Connected {
                continue;
            }
            let enabled = monitor_enabled.load(Relaxed);
            let desktop = if enabled {
                sound.try_recv().ok()
            } else {
                while sound.try_recv().is_ok() {}
                None
            };
            // Sound may be switched on mid-session after a voice-only offer.
            if desktop.is_some() && matches!(route, Route::Voice) {
                route = Route::MixPrimary;
            }
            let desktop = desktop.unwrap_or([0; 960]);
            let mix = enabled && matches!(route, Route::MixPrimary | Route::MixSecondary);
            let (samples, muted) = voice.take(mix.then_some(desktop));
            if muted {
                // Clear Opus lookahead and in-band redundancy from before mute.
                enc.reset_state()?;
            }
            if let Some(measured) = log.voice_loss()
                && loss != measured
            {
                loss = measured;
                enc.set_packet_loss_perc(loss)?;
            }
            let first = enc.encode_vec(&samples, 1500)?;
            target.write(first.into(), 960).await?;
            if let (Some(track), Some(encoder)) = (&mut desktop_track, &mut other) {
                let bytes = encoder.encode_vec(&desktop, 1500)?;
                track.write(bytes.into(), 960).await?;
            }
        }
        anyhow::Ok(())
    }
    .await;
    if result.is_err() {
        let _ = out
            .send(FromLink::Closed(Some("Audio transmission failed".into())))
            .await;
    }
}

#[derive(Default)]
struct Jitter {
    next: Option<u16>,
    packets: VecDeque<(u16, Bytes)>,
}
impl Jitter {
    fn push(&mut self, seq: u16, data: Bytes) {
        let distance = seq.wrapping_sub(*self.next.get_or_insert(seq)) as i16;
        if distance < 0 {
            return;
        }
        if distance > 10 {
            self.packets.clear();
            self.next = Some(seq);
        }
        if !self.packets.iter().any(|(s, _)| *s == seq) {
            self.packets.push_back((seq, data));
        }
    }
    fn play(&mut self, decoder: &mut Decoder) -> Option<Vec<i16>> {
        let seq = self.next?;
        self.next = Some(seq.wrapping_add(1));
        let mut pcm = vec![0; 5760];
        let n = if let Some(i) = self.packets.iter().position(|(s, _)| *s == seq) {
            decoder.decode(&self.packets.remove(i)?.1, &mut pcm, false)
        } else if let Some((_, next)) = self.packets.iter().find(|(s, _)| *s == seq.wrapping_add(1))
        {
            decoder.decode(next, &mut pcm[..960], true)
        } else {
            decoder.decode(&[], &mut pcm[..960], false)
        }
        .ok()?;
        pcm.truncate(n);
        Some(pcm)
    }
}
pub async fn receive(mut tracks: mpsc::Receiver<Remote>, out: mpsc::Sender<FromLink>) {
    while let Some(track) = tracks.recv().await {
        if track.kind().await != RtpCodecKind::Audio {
            continue;
        }
        let Ok(mut decoder) = Decoder::new(48000, Channels::Mono) else {
            return;
        };
        let mut queue = Jitter::default();
        let mut deadline = time::Instant::now();
        loop {
            tokio::select! {
                event = track.poll() => match event {
                    Some(TrackRemoteEvent::OnRtpPacket(p)) => {
                        if queue.next.is_none() || (queue.packets.is_empty() && deadline < time::Instant::now()) {
                            queue.next = None;
                            deadline = time::Instant::now() + PERIOD * 2;
                        }
                        queue.push(p.header.sequence_number, p.payload);
                    }
                    Some(TrackRemoteEvent::OnEnded) | None => break,
                    _ => continue,
                },
                _ = time::sleep_until(deadline), if !queue.packets.is_empty() => {
                    let pcm = queue.play(&mut decoder).unwrap_or_else(|| vec![0; 960]);
                    deadline += Duration::from_secs_f64(pcm.len() as f64 / 48000.);
                    let _ = out.try_send(FromLink::Sound(pcm));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reorder_wrap_and_conceal_a_missing_packet() -> Result<()> {
        let mut queue = Jitter::default();
        let mut encoder = encoder()?;
        let mut decoder = Decoder::new(48000, Channels::Mono)?;
        let block = encoder.encode_vec(&[1000; 960], 1500)?;
        for seq in [65535, 2, 0, 0] {
            queue.push(seq, block.clone().into());
        }
        for next in [0, 1, 2, 3] {
            assert_eq!(queue.play(&mut decoder).unwrap().len(), 960);
            assert_eq!(queue.next, Some(next));
        }
        assert!(queue.packets.is_empty());
        Ok(())
    }
}
