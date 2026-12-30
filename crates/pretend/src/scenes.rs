use Step::*;
use serde_json::{Value, json};

pub type Command = (&'static str, Value, bool);
pub enum Step {
    Send(Value),
    Batch(Vec<Command>),
    Pending,
    Results,
    Pixel(usize, usize, [u8; 3]),
    Listen,
    Speak,
    Pause(u64),
    Directive(&'static str),
    Picture,
    Silence(u64),
    DropLink,
    Gate(&'static str),
    Settings(serde_json::Map<String, Value>),
    Stopped,
}
pub const SCENES: &[&str] = &[
    "listen",
    "task",
    "answer",
    "labels",
    "yes",
    "no",
    "silence",
    "pass",
    "block",
    "cancel",
    "spoken-yes",
    "spoken-yes-split",
    "spoken-no",
    "withdraw-tab",
    "duplicate",
    "drag",
    "relative",
    "scroll",
    "typing",
    "clear",
    "terminal",
    "account",
    "question",
    "speech",
    "planner",
    "expired",
    "lost",
    "hangup",
];

fn command(id: &'static str, body: Value) -> Step {
    Batch(vec![(id, body, true)])
}
fn click(x: i32, y: i32) -> Value {
    json!({"type":"computer.click","x":x,"y":y})
}
fn note(text: &str, x: i32, y: i32, size: i32, color: &str) -> Value {
    json!({"type":"computer.ink","tool":"text1","text":text,"points":[[x,y]],"size":size,"color":color})
}
fn arrow(y: i32) -> Value {
    json!({"type":"computer.ink","tool":"pen","points":[[210,y],[300,y],[285,y-10],[300,y],[285,y+10]],"color":"blue"})
}
pub fn long_text() -> String {
    "café déjà vu 🪁 ".repeat(96)
}

pub fn scene(name: &str) -> Option<Vec<Step>> {
    let ask = json!({"type":"computer.confirm","title":"Press the button?"});
    let button = click(80, 100);
    let focus = command("field", click(80, 40));
    let safety = Send(json!({"type":"computer.safety.started"}));
    let draw = command(
        "stroke",
        json!({"type":"computer.ink","tool":"pen","points":[[100,200],[300,200]],"size":24,"color":"#ff0000"}),
    );
    let mut steps = match name {
        "listen" => vec![Listen],
        "task" => vec![
            Send(json!({"type":"computer.label.updated","title":"Fill the field"})),
            focus,
            command("type", json!({"type":"computer.text","text":"test"})),
            command("button", button),
            Pixel(50, 95, [0, 204, 0]),
            Send(json!({"type":"computer.label.updated","title":""})),
        ],
        "answer" => vec![
            command("small", note("Done", 300, 240, 20, "white")),
            Pause(400),
            command("large", note("Done", 300, 240, 48, "white")),
            Pause(400),
            command("red", note("Done", 300, 240, 48, "red")),
            Pause(600),
        ],
        "labels" => vec![
            Batch(vec![
                ("list", note("☐ Read\n☐ Check", 120, 280, 22, "white"), true),
                ("first", note("@label Start", 140, 100, 24, "yellow"), true),
                ("arrow", arrow(100), true),
            ]),
            Pause(400),
            Batch(vec![
                ("second", note("@label End", 140, 180, 24, "blue"), true),
                ("next", arrow(180), true),
            ]),
            Pause(800),
        ],
        "yes" => vec![
            Batch(vec![("ask", ask, false), ("button", button, true)]),
            Pending,
            Directive("Approved with Tab."),
            Results,
        ],
        "no" | "silence" => vec![Batch(vec![("ask", ask, false), ("button", button, false)])],
        "pass" | "block" => vec![
            safety,
            Pause(300),
            Send(
                json!({"type":"computer.safety.finished","outcome":if name=="pass"{"passed"}else{"blocked"},"explanation":"Check stopped"}),
            ),
            Pause(300),
        ],
        "spoken-yes" | "spoken-yes-split" | "spoken-no" | "withdraw-tab" => {
            let cancel = (
                "withdraw",
                json!({"type":"computer.confirm.cancel","target_command_id":"ask"}),
                true,
            );
            let mut turns = vec![
                Picture,
                Batch(vec![("ask", ask, false), ("old", button.clone(), false)]),
                Pending,
                Pause(1000),
            ];
            if name == "spoken-yes" {
                turns.push(Batch(vec![cancel, ("button", button, true)]));
            } else {
                turns.push(Batch(vec![cancel]));
                if name == "spoken-yes-split" {
                    turns.push(command("button", button));
                }
            }
            turns
        }
        "cancel" => vec![
            Send(json!({"type":"computer.commands","updates":[{"op":"begin","command_id":"ask"}]})),
            Batch(vec![
                ("ask", ask, false),
                (
                    "cancel",
                    json!({"type":"computer.confirm.cancel","target_command_id":"ask"}),
                    true,
                ),
            ]),
        ],
        "duplicate" => vec![Batch(vec![
            ("once", button.clone(), true),
            ("once", button, true),
        ])],
        "drag" => vec![
            command(
                "down",
                json!({"type":"computer.drag","from":{"x":60,"y":180}}),
            ),
            command("move", json!({"type":"computer.move","x":180,"y":240})),
            command("up", json!({"type":"computer.release","button":"left"})),
        ],
        "relative" => vec![
            command("start", json!({"type":"computer.move","x":40,"y":80})),
            command(
                "step",
                json!({"type":"computer.move","x":{"relative":40},"y":{"relative":20}}),
            ),
            command("here", json!({"type":"computer.click"})),
        ],
        "scroll" => vec![command(
            "scroll",
            json!({"type":"computer.scroll","x":400,"y":200,"dy":-120}),
        )],
        "typing" => vec![
            focus,
            command(
                "unicode",
                json!({"type":"computer.text","text":long_text()}),
            ),
        ],
        "clear" => vec![
            draw,
            Pixel(200, 200, [255, 0, 0]),
            command(
                "erase",
                json!({"type":"computer.ink","tool":"eraser","points":[[200,200]],"size":48}),
            ),
            Pixel(200, 200, [255, 255, 255]),
            command("clear", json!({"type":"annotations.clear"})),
            Send(json!({"type":"annotations.clear"})),
        ],
        "terminal" => vec![Batch(vec![("terminal", click(600, 80), false)])],
        "account" => vec![Batch(vec![("account", click(700, 420), false)])],
        "question" => vec![Batch(vec![
            ("ask", ask, false),
            ("answer", click(700, 520), false),
        ])],
        "speech" => vec![Speak],
        "planner" => vec![
            Directive("[Planner] Directive:"),
            Send(json!({"type":"computer.label.updated","title":"[To Planner] Done"})),
            Directive("[Planner] Hold."),
        ],
        "expired" => vec![Send(
            json!({"type":"error","error":{"code":"invalid_session","message":"Session expired"}}),
        )],
        "lost" => vec![Pause(200), DropLink],
        "hangup" => vec![command("hangup", json!({"type":"computer.hangup"}))],
        _ => return None,
    };
    // Pointer actions need a fresh picture before they can be authorised.
    if matches!(
        name,
        "task"
            | "yes"
            | "no"
            | "silence"
            | "duplicate"
            | "drag"
            | "relative"
            | "scroll"
            | "typing"
            | "terminal"
            | "account"
            | "question"
    ) {
        steps.insert(0, Picture);
    }
    if name == "silence" {
        steps.insert(1, Silence(59_000));
    }
    Some(steps)
}
