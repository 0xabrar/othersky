use crate::network::Network;
use anyhow::{Context, Result};
use std::sync::Arc;
use tract_onnx::prelude::Tensor;

struct Step {
    context: Arc<Tensor>,
    token: usize,
}
struct Path {
    start: bool,
    steps: Vec<Step>,
    costs: Vec<f32>,
}
pub struct Search {
    paths: Vec<Path>,
    candidate: Option<(bool, f32)>,
    wait: u8,
}
impl Search {
    pub fn new(net: &Network, paths: Vec<(bool, Vec<usize>)>) -> Result<Self> {
        let mut commands = vec![];
        for (start, ids) in paths {
            let mut last = [0, 0];
            let mut steps = vec![];
            for token in ids {
                steps.push(Step {
                    context: net.context(last)?,
                    token,
                });
                last = [last[1], token as i64];
            }
            commands.push(Path {
                start,
                costs: vec![f32::INFINITY; steps.len() + 1],
                steps,
            });
        }
        Ok(Self {
            paths: commands,
            candidate: None,
            wait: 0,
        })
    }
    pub fn reset(&mut self) {
        self.candidate = None;
        for path in &mut self.paths {
            path.costs.fill(f32::INFINITY)
        }
    }
    pub fn advance(&mut self, net: &Network, frame: &[f32]) -> Result<Option<bool>> {
        // Competing phrases may finish a few frames apart. Compare total costs:
        // averaging would favor the three pieces of STOP over a single START.
        if self.candidate.is_some() {
            self.wait -= 1;
        }
        for path in &mut self.paths {
            let count = path.steps.len();
            let budget = 3.25 * count as f32;
            path.costs[count] = f32::INFINITY;
            path.costs[0] = 0.;
            for (i, step) in path.steps.iter().enumerate().rev() {
                let cost = path.costs[i];
                if cost > budget {
                    continue;
                }
                let output = net.scores(frame, &step.context)?;
                let logits = output.as_slice::<f32>()?;
                let max = logits.iter().copied().fold(f32::NEG_INFINITY, f32::max);
                let log_sum = max + logits.iter().map(|x| (x - max).exp()).sum::<f32>().ln();
                let token = log_sum - logits.get(step.token).context("Invalid token")?;
                path.costs[i] = cost + log_sum - logits[0] + 0.08;
                // Require a strong match at the start so a similar ending cannot trigger the phrase.
                let ceiling = match i {
                    0 => 4.,
                    1 => 8.,
                    _ => 11.,
                };
                if token < ceiling {
                    path.costs[i + 1] = path.costs[i + 1].min(cost + token);
                }
            }
            let cost = path.costs[count];
            if cost < budget && self.candidate.is_none_or(|(_, best)| cost < best) {
                if self.candidate.is_none() {
                    self.wait = 4
                }
                self.candidate = Some((path.start, cost));
            }
        }
        Ok(if self.wait == 0 {
            self.candidate.take().map(|(start, _)| start)
        } else {
            None
        })
    }
}
