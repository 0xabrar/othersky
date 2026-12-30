use crate::{features::Features, network::Network, search::Search};
use anyhow::Result;
use std::collections::VecDeque;

pub struct Listener {
    net: Network,
    search: Search,
    vad: Box<earshot::Detector>,
    features: Features,
    pending: Vec<i16>,
    history: VecDeque<[i16; 256]>,
    remaining: usize,
}
impl Listener {
    pub fn new(net: Network, paths: Vec<(bool, Vec<usize>)>) -> Result<Self> {
        let search = Search::new(&net, paths)?;
        Ok(Self {
            net,
            search,
            vad: earshot::Detector::default_boxed(),
            features: Features::new(),
            pending: vec![],
            history: VecDeque::new(),
            remaining: 0,
        })
    }
    pub fn change(&mut self, paths: Vec<(bool, Vec<usize>)>) -> Result<()> {
        self.search = Search::new(&self.net, paths)?;
        self.reset();
        Ok(())
    }
    pub fn reset(&mut self) {
        self.net.reset();
        self.search.reset();
        self.vad.reset();
        self.features.reset();
        self.pending.clear();
        self.history.clear();
        self.remaining = 0;
    }
    pub fn push(&mut self, input: &[i16]) -> Result<Option<bool>> {
        self.pending.extend_from_slice(input);
        let mut heard = None;
        while self.pending.len() >= 768 {
            let mut samples = [0i16; 256];
            for (dst, group) in samples.iter_mut().zip(self.pending.as_chunks::<3>().0) {
                *dst = ((group[0] as i32 + group[1] as i32 + group[2] as i32) / 3) as i16;
            }
            self.pending.drain(..768);
            self.history.push_back(samples);
            // Keep the leading consonant and enough trailing silence for encoder lookahead.
            if self.vad.predict(samples).as_f32() > 0.35 {
                self.remaining = 48
            }
            if self.remaining == 0 {
                if self.history.len() > 20 {
                    self.history.pop_front();
                }
                continue;
            }
            while let Some(block) = self.history.pop_front() {
                if let Some(frames) = self.features.push(&block) {
                    let audio = self.net.encode(frames)?;
                    for frame in audio.as_slice::<f32>()?.as_chunks::<320>().0 {
                        if let Some(start) = self.search.advance(&self.net, frame)? {
                            self.search.reset();
                            heard = Some(start);
                        }
                    }
                }
            }
            self.remaining -= 1;
            if self.remaining == 0 {
                self.features.reset();
                self.net.reset();
                self.search.reset()
            }
        }
        Ok(heard)
    }
}
