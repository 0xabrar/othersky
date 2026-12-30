use othersky_core::{Action, Axis, Button, Held, Spot};
use serde_json::Value;
use std::time::Duration;

fn axis(v: Option<&Value>) -> Option<Axis> {
    let Some(v) = v else { return Some(Axis::Stay) };
    let (n, relative) = if v.is_number() {
        (v, false)
    } else if let Some(a) = v.get("absolute") {
        (a, false)
    } else {
        (&v["relative"], true)
    };
    let n = n.as_f64()? as f32;
    n.is_finite()
        .then_some(if relative { Axis::By(n) } else { Axis::At(n) })
}
fn spot(v: &Value) -> Option<Spot> {
    Some([axis(v.get("x"))?, axis(v.get("y"))?])
}
fn endpoint(v: &Value) -> Option<Spot> {
    let p = spot(v)?;
    (p != [Axis::Stay; 2]).then_some(p)
}
fn button(s: &str) -> Option<Button> {
    match s.to_ascii_lowercase().as_str() {
        "left" => Some(Button::Left),
        "right" => Some(Button::Right),
        "middle" => Some(Button::Middle),
        _ => None,
    }
}
fn key(s: &str) -> Option<String> {
    (!s.is_empty() && !s.contains('\0')).then(|| s.to_owned())
}
fn scroll(v: &Value) -> Option<Action> {
    let legacy = v["y"].is_number()
        && ["x", "dx", "dy", "delta_x", "delta_y"]
            .iter()
            .all(|k| v.get(*k).is_none());
    let amount = |a, b| -> Option<i32> {
        let Some(n) = v.get(a).or_else(|| v.get(b)) else {
            return Some(0);
        };
        let d = n.as_f64()?;
        Some(if d == 0. {
            0
        } else {
            -(d.signum() as i32) * (d.abs() / 40.).round_ties_even().clamp(1., 10.) as i32
        })
    };
    Some(Action::Scroll {
        at: if legacy { [Axis::Stay; 2] } else { spot(v)? },
        right: amount("dx", "delta_x")?,
        down: if legacy {
            amount("y", "y")?
        } else {
            amount("dy", "delta_y")?
        },
    })
}
pub(super) fn parse(kind: &str, v: &Value) -> Option<Action> {
    let default_button = || match v.get("button") {
        None => Some(Button::Left),
        Some(b) => button(b.as_str()?),
    };
    Some(match kind.strip_prefix("computer.")? {
        "move" => Action::Move(spot(v)?),
        "click" => {
            let n = match v.get("count").or_else(|| v.get("clicks")) {
                None => 1,
                Some(n) => n.as_u64()?,
            };
            if !(1..=3).contains(&n) {
                return None;
            }
            Action::Click {
                at: spot(v)?,
                button: default_button()?,
                times: n as u8,
            }
        }
        "drag" => {
            if v.get("path").is_some() {
                return None;
            }
            let from = match v.get("from") {
                Some(p) => endpoint(p)?,
                None => [Axis::Stay; 2],
            };
            let to = if let Some(p) = v.get("to") {
                Some(endpoint(p)?)
            } else if v.get("x").is_some() || v.get("y").is_some() {
                Some(endpoint(v)?)
            } else {
                None
            };
            Action::Drag {
                from,
                to,
                button: default_button()?,
            }
        }
        "hold" | "release" => {
            let held = if let Some(s) = v["button"].as_str().filter(|s| !s.is_empty()) {
                Some(Held::Button(button(s)?, spot(v)?))
            } else {
                super::first(v, &["key", "character"])
                    .filter(|s| !s.is_empty())
                    .map(|s| Held::Key(s.to_ascii_lowercase()))
            };
            if kind == "computer.hold" {
                Action::Hold(held?)
            } else {
                Action::Release(held)
            }
        }
        "text" => {
            let s = v["text"].as_str()?;
            if s.contains('\0') {
                return None;
            }
            Action::Type(s.replace("\r\n", "\n").replace('\r', "\n"))
        }
        "press" => Action::Press(key(super::first(v, &["character", "key"])?)?),
        "hotkey" => {
            if let Some(name) = v["name"].as_str() {
                let name = name.to_ascii_lowercase();
                if !matches!(
                    name.as_str(),
                    "spotlight"
                        | "spotlight_window"
                        | "show_desktop"
                        | "space_left"
                        | "space_right"
                ) {
                    return None;
                }
                Action::Shortcut(name)
            } else {
                let keys = v["keys"].as_array()?;
                if keys.is_empty() {
                    return None;
                }
                Action::Chord(
                    keys.iter()
                        .map(|k| key(k.as_str()?))
                        .collect::<Option<_>>()?,
                )
            }
        }
        "scroll" => scroll(v)?,
        "sleep" | "wait" => {
            let seconds = v["duration"]
                .as_f64()
                .or_else(|| v["seconds"].as_f64())
                .or_else(|| v["ms"].as_f64().map(|n| n / 1000.))
                .unwrap_or(if kind == "computer.sleep" { 0.1 } else { 0.25 });
            Action::Wait(Duration::from_secs_f64(seconds.clamp(0., 2.)))
        }
        _ => return None,
    })
}
