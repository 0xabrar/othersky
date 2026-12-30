//! The Skydive data channel. A reader belongs to one connection.
mod action;
mod drawing;
mod send;
use othersky_core::log;
use othersky_core::{Command, Question, Request};
pub use send::*;
use serde_json::Value;
use std::collections::HashSet;

#[derive(Debug, PartialEq)]
pub enum Incoming {
    Ready {
        revision: Option<u64>,
    },
    Commands(Vec<Update>),
    Accepted {
        event_id: String,
    },
    Label(String),
    CancelAsk(Option<String>),
    Clear,
    SafetyStarted,
    SafetyFinished {
        blocked: Option<String>,
    },
    Closed {
        failed: Option<String>,
    },
    Error {
        code: String,
        message: String,
        fatal: bool,
    },
    Ignored,
}
#[derive(Debug, PartialEq)]
pub enum Update {
    Begun { id: String },
    Ready(Result<Command, BadCommand>),
}
#[derive(Debug, PartialEq)]
pub struct BadCommand {
    pub id: String,
}
#[derive(Debug, PartialEq)]
pub struct Broken;
impl std::fmt::Display for Broken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Invalid Skydive message")
    }
}
impl std::error::Error for Broken {}

#[derive(Default)]
pub struct Reader {
    ready: bool,
    seen: HashSet<String>,
    started: HashSet<String>,
    size: Option<[u32; 2]>,
}
impl Reader {
    pub fn new(size: [u32; 2]) -> Self {
        Self {
            size: Some(size),
            ..Self::default()
        }
    }
    pub fn resize(&mut self, size: [u32; 2]) {
        self.size = Some(size)
    }
    pub fn read(&mut self, text: &str) -> Result<Incoming, Broken> {
        let v: Value = serde_json::from_str(text).map_err(|_| Broken)?;
        use Incoming::*;
        if matches!(
            v["type"].as_str(),
            Some(
                "computer.label.updated" | "error" | "session.closed" | "computer.safety.finished"
            )
        ) {
            log::words(|| {
                format!(
                    "Skydive {}",
                    v.to_string().chars().take(600).collect::<String>()
                )
            })
        }
        Ok(match v["type"].as_str().ok_or(Broken)? {
            "session.created" => {
                self.ready = true;
                Ready {
                    revision: v["session"]["state_revision"].as_u64(),
                }
            }
            "computer.commands" => Commands(self.batch(v["updates"].as_array().ok_or(Broken)?)?),
            "input.accepted" => Accepted {
                event_id: v["client_event_id"].as_str().ok_or(Broken)?.into(),
            },
            "computer.label.updated" => Label(line(
                first(&v, &["title", "text", "label"]).unwrap_or_default(),
            )),
            "computer.confirm.cancel" => CancelAsk(target(&v)),
            "annotations.clear" => Clear,
            "computer.safety.started" => SafetyStarted,
            "computer.safety.finished" => SafetyFinished {
                blocked: (v["outcome"] == "blocked")
                    .then(|| short(v["explanation"].as_str().unwrap_or("Action blocked"))),
            },
            "session.closed" => Closed {
                failed: v["reason"]
                    .as_str()
                    .filter(|s| s.ends_with("_error"))
                    .map(short),
            },
            "error" => Error {
                code: short(v["error"]["code"].as_str().unwrap_or_default()),
                message: short(v["error"]["message"].as_str().unwrap_or_default()),
                fatal: !self.ready,
            },
            _ => {
                log::line(|| format!("ignored event: {}", outline(&v, "")));
                Ignored
            }
        })
    }
    fn batch(&mut self, updates: &[Value]) -> Result<Vec<Update>, Broken> {
        let mut out = Vec::new();
        for u in updates {
            let id = u["command_id"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .ok_or(Broken)?;
            let op = u["op"].as_str().ok_or(Broken)?;
            if self.seen.contains(id) {
                continue;
            }
            match op {
                "begin" | "delta" => {
                    if self.started.insert(id.into()) {
                        log::words(|| {
                            format!(
                                "begins {}",
                                u["command"]["type"].as_str().unwrap_or("something")
                            )
                        });
                        out.push(Update::Begun { id: id.into() })
                    }
                }
                "ready" => {
                    let c = &u["command"];
                    let kind = c["type"].as_str().ok_or(Broken)?;
                    if kind.starts_with("computer.confirm") {
                        log::line(|| format!("asked: {}", outline(c, "")))
                    }
                    log::words(|| told(id, kind, c));
                    self.started.remove(id);
                    self.seen.insert(id.into());
                    out.push(Update::Ready(
                        request(id, kind, c, self.size)
                            .map(|request| Command {
                                id: id.into(),
                                request,
                            })
                            .ok_or_else(|| {
                                log::line(|| format!("not understood: {kind} {}", outline(c, "")));
                                BadCommand { id: id.into() }
                            }),
                    ));
                }
                _ => return Err(Broken),
            }
        }
        Ok(out)
    }
}
/// How a message is built, for `--log`: names of fields and numbers. Words are left out, except
/// for the few fields that choose a look and never hold what a person said or saw.
fn outline(v: &Value, name: &str) -> String {
    const LOOKS: [&str; 14] = [
        "type",
        "tool",
        "shape",
        "kind",
        "mode",
        "fit",
        "color",
        "colour",
        "fill",
        "stroke",
        "background",
        "background_color",
        "backgroundColor",
        "tint",
    ];
    match v {
        Value::Object(o) => {
            let fields = o
                .iter()
                .map(|(k, v)| format!("{}:{}", short(k), outline(v, k)));
            format!("{{{}}}", fields.take(40).collect::<Vec<_>>().join(","))
        }
        Value::Array(a) => match a.first() {
            Some(first) => format!("[{} x {}]", a.len(), outline(first, name)),
            None => "[]".into(),
        },
        Value::String(s)
            if LOOKS.contains(&name)
                && s.len() <= 24
                && s.chars()
                    .all(|c| c.is_ascii_alphanumeric() || "#._-".contains(c)) =>
        {
            s.clone()
        }
        Value::String(_) => "text".into(),
        other => other.to_string(),
    }
}
/// What Skydive said or did, for `--log-words`. What it types into other apps is only counted.
fn told(id: &str, kind: &str, v: &Value) -> String {
    let tail: String = id.chars().rev().take(5).collect();
    let mut v = v.clone();
    if kind == "computer.text"
        && let Some(n) = v["text"].as_str().map(|s| s.chars().count())
    {
        v["text"] = format!("{n} letters").into()
    }
    if let Some(o) = v.as_object_mut() {
        o.remove("type");
    }
    let what: String = v.to_string().chars().take(600).collect();
    format!("Skydive [{tail}] {kind} {what}")
}
fn short(s: &str) -> String {
    line(s)
        .chars()
        .filter(|c| !c.is_control())
        .take(200)
        .collect()
}
fn first<'a>(v: &'a Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter().find_map(|k| v[*k].as_str())
}
fn line(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}
fn target(v: &Value) -> Option<String> {
    first(v, &["target_command_id", "confirm_id", "command_id"])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
}
fn request(id: &str, kind: &str, v: &Value, size: Option<[u32; 2]>) -> Option<Request> {
    Some(match kind {
        "computer.confirm" => {
            let title = first(
                v,
                &[
                    "title",
                    "prompt",
                    "text",
                    "message",
                    "description",
                    "action",
                ],
            )
            .map(line)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "Action confirmation requested".into());
            let mut detail = first(
                v,
                &[
                    "description",
                    "message",
                    "body",
                    "detail",
                    "reason",
                    "text",
                    "action",
                ],
            )
            .unwrap_or_default()
            .lines()
            .map(line)
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
            if detail.eq_ignore_ascii_case(&title) {
                detail.clear()
            }
            Request::Ask(Question {
                id: id.into(),
                title,
                detail,
                about: drawing::point(&v["at"]),
            })
        }
        "computer.confirm.cancel" => Request::CancelAsk(target(v)),
        "computer.hangup" | "computer.stop" => Request::Hangup,
        "computer.inspect" => Request::Nothing,
        _ => {
            if let Some(a) = action::parse(kind, v) {
                Request::Act(a)
            } else {
                Request::Draw(drawing::parse(kind, v, size)?)
            }
        }
    })
}

#[cfg(test)]
mod tests;
