use rustfft::{Fft, FftPlanner, num_complex::Complex32};
use std::{f32::consts::TAU, sync::Arc};

pub struct Features {
    window: [f32; 400],
    filters: [Vec<(usize, f32)>; 80],
    fft: Arc<dyn Fft<f32>>,
    samples: Vec<f32>,
    frames: Vec<f32>,
}
impl Features {
    pub fn new() -> Self {
        let mel = |hz: f32| (1. + hz / 700.).ln();
        let filters = std::array::from_fn(|band| {
            (0..256)
                .filter_map(|bin| {
                    let m = (mel(bin as f32 * 31.25) - mel(20.)) * 81. / (mel(7600.) - mel(20.));
                    let w = 1. - (m - (band + 1) as f32).abs();
                    (w > 0.).then_some((bin, w))
                })
                .collect()
        });
        Self {
            window: std::array::from_fn(|i| (0.5 - 0.5 * (TAU * i as f32 / 399.).cos()).powf(0.85)),
            filters,
            fft: FftPlanner::new().plan_fft_forward(512),
            samples: vec![],
            frames: vec![],
        }
    }
    pub fn reset(&mut self) {
        self.samples.clear();
        self.frames.clear()
    }
    pub fn push(&mut self, samples: &[i16]) -> Option<&[f32]> {
        self.samples
            .extend(samples.iter().map(|&x| x as f32 / 32768.));
        if self.frames.len() >= 45 * 80 {
            self.frames.drain(..32 * 80);
        }
        while self.samples.len() >= 400 {
            let mut spectrum = [Complex32::default(); 512];
            let mean = self.samples[..400].iter().sum::<f32>() / 400.;
            let mut prev = self.samples[0] - mean;
            for (i, &w) in self.window.iter().enumerate() {
                let x = self.samples[i] - mean;
                spectrum[i].re = w * (x - 0.97 * prev);
                prev = x;
            }
            self.fft.process(&mut spectrum);
            self.frames.extend(self.filters.iter().map(|filter| {
                filter
                    .iter()
                    .map(|&(i, w)| spectrum[i].norm_sqr() * w)
                    .sum::<f32>()
                    .max(f32::EPSILON)
                    .ln()
            }));
            self.samples.drain(..160);
        }
        self.frames.get(..45 * 80)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn overlapping_chunks_keep_exactly_thirteen_frames() {
        let mut features = Features::new();
        assert!(features.push(&[0; 7439]).is_none());
        let frames = features.push(&[0]).expect("45 frames");
        assert!(frames.iter().all(|x| *x == f32::EPSILON.ln()));
        assert!(features.push(&[0; 5119]).is_none());
        assert!(features.push(&[0]).is_some());
        features.reset();
        assert!(features.push(&[0; 5120]).is_none());
    }
}
