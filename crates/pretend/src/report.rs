use crate::Step;
use serde_json::Value;
use std::fmt::{self, Display};

#[derive(Default)]
pub struct Report {
    expected: Vec<(&'static str, bool)>,
    pub received: Vec<(String, bool)>,
    pub issues: Vec<&'static str>,
    pub inputs: usize,
    pub samples: usize,
    pub frames: usize,
    pub sent: usize,
    pub(crate) expect_clear: bool,
}
impl Report {
    pub fn new(steps: &[Step]) -> Self {
        let mut report = Self::default();
        report.expect_clear = steps.iter().any(|s| matches!(s, Step::Gate("halted")));
        for step in steps {
            if let Step::Batch(commands) = step {
                for (id, _, ok) in commands {
                    if !report.expected.iter().any(|(key, _)| key == id) {
                        report.expected.push((id, *ok));
                    }
                }
            }
        }
        report
    }
    pub fn record(&mut self, message: &Value) {
        let Some(rows) = message["results"].as_array().filter(|r| !r.is_empty()) else {
            self.issues.push("empty results");
            return;
        };
        if !message["held_modifiers"].is_array() {
            self.issues.push("missing held modifiers")
        }
        for row in rows {
            let id = row["command_id"].as_str().unwrap_or_default();
            if !self.expected[..self.sent].iter().any(|(key, _)| *key == id) {
                self.issues.push("unexpected result");
            }
            let success = row["status"] == "succeeded";
            if !row["timestamp"].is_u64()
                || (!success && (row["status"] != "failed" || row["code"] != "execution_failed"))
                || (success && row.get("code").is_some())
            {
                self.issues.push("invalid result")
            }
            self.received.push((id.to_owned(), success));
        }
    }
    fn verdict(&self, index: usize) -> &'static str {
        let (id, ok) = self.expected[index];
        let mut found = self.received.iter().enumerate().filter(|(_, r)| r.0 == id);
        let Some((position, actual)) = found.next() else {
            return "missing";
        };
        if found.next().is_some() {
            "duplicate"
        } else if actual.1 != ok {
            "wrong outcome"
        } else if position != index {
            "out of order"
        } else {
            "once in order"
        }
    }
    pub fn matched(&self) -> bool {
        !self.expect_clear
            && self.issues.is_empty()
            && self.expected.len() == self.received.len()
            && (0..self.expected.len()).all(|i| self.verdict(i) == "once in order")
    }
}
impl Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, (id, ok)) in self.expected.iter().enumerate() {
            writeln!(
                f,
                "{id} expected {} — {}",
                if *ok { "success" } else { "failure" },
                self.verdict(i)
            )?;
        }
        for issue in &self.issues {
            writeln!(f, "{issue}")?;
        }
        write!(
            f,
            "{} ({} inputs, {} audio samples, {} pictures)",
            if self.matched() { "PASS" } else { "FAIL" },
            self.inputs,
            self.samples,
            self.frames
        )
    }
}
