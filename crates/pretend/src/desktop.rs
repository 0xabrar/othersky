//! Extra rendezvous for the X11 driver. The normal engine scripts stay independent of stdin.
use crate::{
    Step::{self, *},
    scene,
};
use serde_json::json;

pub fn desktop(name: &str) -> Option<Vec<Step>> {
    let click = |id, x, y, ok| Batch(vec![(id, json!({"type":"computer.click","x":x,"y":y}), ok)]);
    let title = || Send(json!({"type":"computer.label.updated","title":"Fill the field"}));
    let checking = || Send(json!({"type":"computer.safety.started"}));
    let mut steps = match name {
        "profile" => vec![Listen, Picture, Gate("listening"), title(), Gate("working")],
        "settings" => vec![
            Picture,
            Batch(vec![(
                "hover",
                json!({"type":"computer.move","x":480,"y":28}),
                true,
            )]),
            Gate("buttons"),
            click("settings", 540, 77, true),
            Gate("panel"),
            click("replies", 568, 345, true),
            Gate("replies"),
            click("large", 593, 340, true),
            Gate("large"),
        ],
        "entry" => vec![
            Picture,
            Gate("entry"),
            click("entry", 480, 77, false),
            Batch(vec![(
                "type",
                json!({"type":"computer.text","text":"test"}),
                false,
            )]),
        ],
        "change" => vec![
            Picture,
            title(),
            Gate("change"),
            click("button", 80, 100, true),
            Pixel(50, 95, [0, 204, 0]),
        ],
        "interrupt" => vec![
            Picture,
            title(),
            Gate("move"),
            // Waits continue during mouse use. Only real input should pause.
            click("queued", 80, 100, false),
            Pause(50),
            click("late", 80, 100, false),
            Gate("halted"),
        ],
        "kill" => vec![
            Picture,
            click("focus", 80, 40, true),
            Batch(vec![(
                "hold",
                json!({"type":"computer.hold","key":"shift"}),
                true,
            )]),
            Gate("held"),
        ],
        "used" => vec![Send(
            json!({"type":"error","error":{"code":"rate_limit_exceeded","message":"Limit reached"}}),
        )],
        "account" => vec![Picture, Gate("account"), click("account", 480, 200, false)],
        "stop-connecting" => vec![Stopped],
        "stop-listening" => vec![Picture, Listen, Stopped],
        "stop-working" => vec![Picture, Listen, title(), Stopped],
        "stop-checking" => vec![Picture, Listen, checking(), Stopped],
        "stop-question" => vec![
            Picture,
            Listen,
            Batch(vec![(
                "ask",
                json!({"type":"computer.confirm","title":"Press the button?"}),
                false,
            )]),
            Stopped,
        ],
        "mouse" => scene("yes")?,
        // As the live service asks: with the spot of the button.
        "about" => vec![
            Picture,
            Batch(vec![
                (
                    "ask",
                    json!({"type":"computer.confirm","action":"Press the button?","at":[80.0,100.0],"ms":5000.0}),
                    false,
                ),
                (
                    "button",
                    json!({"type":"computer.click","x":80,"y":100}),
                    true,
                ),
            ]),
            Pending,
            Directive("Approved with Tab."),
            Results,
        ],
        _ => scene(name)?,
    };
    match name {
        "duplicate" | "relative" | "scroll" | "drag" | "typing" | "clear" | "terminal"
        | "speech" | "cancel" | "entry" | "account" => steps.push(Gate("result")),
        "answer" => {
            for (i, label) in [(5, "red"), (3, "large"), (1, "small")] {
                steps.insert(i, Gate(label));
            }
        }
        "labels" => steps.extend([
            Gate("checklist"),
            Directive(""),
            Gate("later"),
            Directive(""),
            Gate("final"),
        ]),
        "pass" | "block" => steps.insert(1, Gate("checking")),
        "task" => steps.insert(3, Gate("working")),
        "planner" => steps.insert(0, Gate("goal")),
        "listen" => {
            steps.insert(0, Gate("connecting"));
            steps.extend([Picture, Gate("listening"), Directive("")]);
        }
        _ => {}
    }
    Some(steps)
}
