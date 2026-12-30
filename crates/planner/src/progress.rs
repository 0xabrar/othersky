use othersky_core::{Action, Request};
use serde::Serialize;
use serde_json::{Value, json};
use std::{collections::VecDeque, time::Instant};

pub(super) fn push<T>(history: &mut VecDeque<T>, value: T) {
    if history.len() == 16 {
        history.pop_front();
    }
    history.push_back(value);
}

struct Report {
    number: u64,
    text: String,
    at: Instant,
}

#[derive(Serialize)]
struct Summary {
    kind: &'static str,
    succeeded: bool,
    count: u64,
}

#[derive(Default)]
pub(super) struct Progress {
    pub number: u64,
    pub unread: u64,
    reports: VecDeque<Report>,
    observations: VecDeque<Value>,
    actions: VecDeque<Summary>,
    succeeded: u64,
    failed: u64,
}
impl Progress {
    pub fn latest(&self) -> Option<&str> {
        self.reports.back().map(|r| r.text.as_str())
    }
    pub fn observe(&mut self, text: &str, reply: bool, at: Instant) {
        let text = text.trim();
        if text.is_empty() {
            return;
        }
        if let Some(report) = text.strip_prefix("[To Planner]") {
            let text: String = report.trim().chars().take(512).collect();
            if text.is_empty()
                || self
                    .reports
                    .back()
                    .is_some_and(|r| r.number == self.number && r.text == text)
            {
                return;
            }
            push(
                &mut self.reports,
                Report {
                    number: self.number,
                    text,
                    at,
                },
            );
            self.unread += 1;
        } else {
            let item = if reply {
                json!({"reply":text.chars().take(512).collect::<String>()})
            } else {
                json!({"label":text.chars().take(256).collect::<String>()})
            };
            if self.observations.back() != Some(&item) {
                push(&mut self.observations, item)
            }
        }
    }
    pub fn record(&mut self, request: &Request, succeeded: bool) {
        if succeeded {
            self.succeeded += 1
        } else {
            self.failed += 1
        }
        let kind = match request {
            Request::Act(a) => match a {
                Action::Click { .. } => "click",
                Action::Drag { .. } => "drag",
                Action::Move(_) => "move",
                Action::Scroll { .. } => "scroll",
                Action::Wait(_) => "wait",
                Action::Type(_) => "text",
                _ => "key/button",
            },
            Request::Ask(_) => "confirmation",
            Request::Draw(_) => "drawing",
            _ => "other",
        };
        if let Some(last) = self.actions.back_mut()
            && last.kind == kind
            && last.succeeded == succeeded
        {
            last.count += 1
        } else {
            push(
                &mut self.actions,
                Summary {
                    kind,
                    succeeded,
                    count: 1,
                },
            )
        }
    }
    pub fn context(&self, now: Instant) -> Value {
        let reports = self
            .reports
            .iter()
            .map(|r| {
                json!({"text":r.text,"directive_number":r.number,
            "queue_number":0,"age_seconds":now.duration_since(r.at).as_secs()})
            })
            .collect::<Vec<_>>();
        json!({"directive_number":self.number,"succeeded":self.succeeded,"failed":self.failed,
        "recent_actions":self.actions,"observations":self.observations,"reports":reports,"new_reports":self.unread})
    }
}
