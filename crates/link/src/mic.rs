use crate::{audio::Block, log::Counters};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex, atomic::Ordering::Relaxed},
};

const CAPACITY: usize = 8;

#[derive(Default)]
struct Speech {
    vad: earshot::Detector,
    pending: Vec<i16>,
}

impl Speech {
    fn detect(&mut self, samples: &Block) -> bool {
        // Earshot consumes 16 ms at 16 kHz. The leftover samples belong to the next tick.
        self.pending.extend(
            samples
                .as_chunks::<3>()
                .0
                .iter()
                .map(|group| (group.iter().copied().map(i32::from).sum::<i32>() / 3) as i16),
        );
        let (frames, tail) = self.pending.as_chunks::<{ earshot::FRAME_SIZE }>();
        let mut speech = false;
        for frame in frames {
            speech |= self.vad.predict(*frame).is_voice();
        }
        let used = self.pending.len() - tail.len();
        self.pending.drain(..used);
        speech
    }
}

#[derive(Default)]
struct Input {
    speech: Speech,
    quiet: u8,
    /// Goes up with speech and down without, so one odd noise is not yet talking.
    voiced: u8,
    talking: bool,
    frames: VecDeque<(Block, bool)>,
    preroll: VecDeque<Block>,
    hold: u8,
    reset_encoder: bool,
}

impl Input {
    fn take(&mut self, desktop: Option<Block>) -> Block {
        let (mic, speech) = self.frames.pop_front().unwrap_or(([0; 960], false));
        let Some(desktop) = desktop else {
            self.preroll.clear();
            self.hold = 0;
            return mic;
        };
        // With just one accepted track, save the first syllable and bridge pauses.
        self.preroll.push_back(mic);
        let delayed = if self.preroll.len() > 5 {
            self.preroll.pop_front().unwrap_or([0; 960])
        } else {
            [0; 960]
        };
        if speech {
            self.hold = 21;
        }
        if self.hold == 0 {
            desktop
        } else {
            self.hold -= 1;
            delayed
        }
    }
}

pub(crate) struct Mic {
    input: Mutex<Input>,
    log: Arc<Counters>,
}

impl Mic {
    pub fn new(log: Arc<Counters>) -> Self {
        Self {
            input: Mutex::new(Input {
                quiet: 40,
                ..Input::default()
            }),
            log,
        }
    }
    pub fn push(&self, samples: &[i16]) -> bool {
        let Ok(block) = samples.try_into() else {
            return false;
        };
        self.log.mic.fetch_add(1, Relaxed);
        self.log.peak.fetch_max(
            samples
                .iter()
                .map(|s| u64::from(s.unsigned_abs()))
                .max()
                .unwrap_or_default(),
            Relaxed,
        );
        let mut input = self.input.lock().expect("mic input");
        let speech = input.speech.detect(&block);
        let started = speech && input.quiet >= 40;
        input.quiet = if speech {
            0
        } else {
            input.quiet.saturating_add(1)
        };
        input.voiced = if speech {
            (input.voiced + 1).min(10)
        } else {
            input.voiced.saturating_sub(1)
        };
        input.talking = if input.talking {
            input.quiet < 30
        } else {
            input.voiced >= 5
        };
        if input.frames.len() == CAPACITY {
            input.frames.pop_front();
            self.log.dropped.fetch_add(1, Relaxed);
        }
        input.frames.push_back((block, speech));
        started
    }
    pub fn take(&self, desktop: Option<Block>) -> (Block, bool) {
        let mut input = self.input.lock().expect("mic input");
        (
            input.take(desktop),
            std::mem::take(&mut input.reset_encoder),
        )
    }
}

/// Dropping the session's microphone sink on mute also discards the preroll.
pub struct VoiceInput(pub(crate) Arc<Mic>);
impl VoiceInput {
    /// Someone is talking, or stopped less than 600 ms ago.
    pub fn talking(&self) -> bool {
        self.0.input.lock().expect("mic input").talking
    }
    /// True once per utterance, after at least 800 ms of quiet.
    pub fn feed(&self, samples: &[i16]) -> bool {
        self.0.push(samples)
    }
}
impl Drop for VoiceInput {
    fn drop(&mut self) {
        let mut input = self.0.input.lock().expect("mic input");
        *input = Input {
            quiet: 40,
            reset_encoder: true,
            ..Input::default()
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newest_eight_survive_and_mic_alone_is_never_gated() {
        let mic = Mic::new(Arc::default());
        mic.push(&[42; 960]);
        assert_eq!(mic.take(None).0, [42; 960]);
        for n in 1..=10 {
            mic.push(&[n; 960]);
        }
        assert_eq!(mic.log.dropped.load(Relaxed), 2);
        for n in 3..=10 {
            assert_eq!(mic.take(None).0, [n; 960]);
        }
        assert_eq!(mic.take(None).0, [0; 960]);
    }

    #[test]
    fn loud_noise_does_not_take_over_but_quiet_speech_does() {
        let mic = VoiceInput(Arc::new(Mic::new(Arc::default())));
        let desktop = [3000; 960];
        let mut click = [0; 960];
        click[900] = i16::MAX;
        assert!(!mic.feed(&click));
        assert_eq!(mic.0.take(Some(desktop)).0, desktop);
        for _ in 0..50 {
            assert!(!mic.feed(&[0; 960]));
            assert_eq!(mic.0.take(Some(desktop)).0, desktop);
        }
        // eSpeak NG, "yes, go ahead", signed 8-bit mono at 16 kHz. Peak below 0.03.
        let mut starts = 0;
        let mut heard = false;
        for chunk in include_bytes!("yes.pcm").chunks_exact(320) {
            let block: Block = std::array::from_fn(|i| i16::from(chunk[i / 3] as i8) * 7);
            starts += usize::from(mic.feed(&block));
            let sent = mic.0.take(Some(desktop)).0;
            heard |= sent != desktop && sent != [0; 960];
        }
        assert_eq!(starts, 1);
        assert!(heard);
        let input = mic.0.clone();
        mic.feed(&[100; 960]);
        drop(mic);
        assert_eq!(input.take(None), ([0; 960], true));
        assert_eq!(input.take(Some(desktop)), (desktop, false));
    }

    #[test]
    fn mic_keeps_onset_and_four_hundred_ms_of_pauses() {
        let mut input = Input::default();
        let desktop = [3000; 960];
        input.frames.push_back(([100; 960], false));
        assert_eq!(input.take(Some(desktop)), desktop);
        for _ in 0..4 {
            input.take(Some(desktop));
        }
        input.frames.push_back(([600; 960], true));
        assert_eq!(input.take(Some(desktop)), [100; 960]);
        for n in 1..=20 {
            assert_eq!(
                input.take(Some(desktop)),
                if n == 5 { [600; 960] } else { [0; 960] }
            );
        }
        assert_eq!(input.take(Some(desktop)), desktop);
    }
}
