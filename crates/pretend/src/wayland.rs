//! Rendezvous for tests/desktops. Positions are in the picture sent to the peer.
use othersky_pretend::{
    Step::{self, *},
    scene,
};
use serde_json::json;

pub fn script(name: &str) -> Option<Vec<Step>> {
    let click = |x, y| json!({"type":"computer.click","x":x,"y":y});
    let press = |key: &str| json!({"type":"computer.press","key":key});
    let ink = || {
        Batch(vec![(
            "ink",
            json!({"type":"computer.ink","tool":"pen","points":[[120,300],[480,300]],"size":24,"color":"#ff0000"}),
            true,
        )])
    };
    let mut steps = vec![Picture, Listen, Gate("ready")];
    match name {
        "notes" => steps.extend([
            Batch(vec![("note", json!({"type":"computer.ink","tool":"text1","text":"Blue target","points":[[300,300]],"size":24,"color":"white"}), true)]),
            Pause(800),
        ]),
        "connecting" => steps.insert(0, Gate("connecting")),
        "granted" => steps.push(Batch(vec![("allowed", click(192, 216), true)])),
        "refused" => steps.insert(0, Gate("unexpected-offer")),
        "picture" => steps.extend([
            Pixel(90, 300, [32, 64, 128]),
            Pixel(192, 216, [255, 204, 0]),
            Pixel(1088, 576, [255, 204, 0]),
        ]),
        "grid" | "scale1" | "scale1.5" | "scale2" | "two" => {
            let (w, h) = match name {
                "scale1.5" => (852, 480),
                "scale2" => (640, 360),
                _ => (1280, 720),
            };
            let mut ids = ["a", "b", "c", "d", "e", "f", "g", "h", "i"].into_iter();
            for y in [30, 55, 80] {
                for x in [15, 50, 85] {
                    let (x, y) = ((x * w + 50) / 100, (y * h + 50) / 100);
                    steps.push(Pixel(x, y, [255, 204, 0]));
                    steps.push(Batch(vec![(ids.next()?, click(x, y), true)]));
                }
            }
            if name == "two" {
                steps.extend([
                    Pixel(1920, 396, [0, 255, 128]),
                    Batch(vec![("right", click(1920, 396), true)]),
                ]);
            }
        }
        "double" => steps.push(Batch(vec![(
            "double",
            json!({"type":"computer.click","x":192,"y":216,"count":2}),
            true,
        )])),
        "drag" | "scroll" => steps.extend(scene(name)?.into_iter().skip(1)),
        "typing" => steps.push(Batch(vec![
            ("focus", click(192, 216), true),
            (
                "unicode",
                json!({"type":"computer.text","text":"café déjà vu 🪁"}),
                true,
            ),
        ])),
        "modifiers" => steps.push(Batch(vec![
            ("hold", json!({"type":"computer.hold","key":"shift"}), true),
            ("click", click(192, 216), true),
            (
                "release",
                json!({"type":"computer.release","key":"shift"}),
                true,
            ),
            ("plain", click(640, 396), true),
        ])),
        "overlay" | "view-only" => {
            steps.extend([ink(), Pixel(300, 300, [255, 0, 0])]);
            steps.push(Batch(vec![("through", click(300, 300), name == "overlay")]));
            if name == "view-only" {
                steps.push(Batch(vec![("key", press("a"), false)]));
            }
        }
        "cursor" | "takeover" => {
            steps.push(Batch(vec![(
                "move",
                json!({"type":"computer.move","x":300,"y":300}),
                true,
            )]));
            steps.push(Gate("borrowed"));
            if name == "takeover" {
                steps.push(Batch(vec![("queued", click(850, 400), false)]));
            }
        }
        "terminal" | "account" | "personal" | "entry" => {
            let (x, y) = match name {
                "entry" => (640, 77),
                "terminal" => (192, 216),
                _ => (510, 220),
            };
            steps.push(Batch(vec![
                ("blocked", click(x, y), false),
                ("key", press("a"), false),
            ]));
            if name == "entry" {
                steps.extend([Gate("type"), Directive("hi")]);
            }
        }
        "timeout" => steps.extend(scene("silence")?.into_iter().skip(1)),
        "tab" | "no-tab" | "sent" => {
            steps.extend([
                Batch(vec![(
                    "ask",
                    json!({"type":"computer.confirm","title":"Press the button?"}),
                    false,
                )]),
                Pending,
                Pause(1300),
                Gate("question"),
            ]);
            if name == "sent" {
                steps.extend([
                    Batch(vec![
                        ("tab", press("tab"), false),
                        ("yes", json!({"type":"computer.text","text":"yes"}), false),
                        ("approve", click(640, 125), false),
                    ]),
                    Pending,
                    Pause(1500),
                    Gate("deny"),
                ]);
            } else {
                // Even a yes ends the command as failed. Approval follows as text.
                steps.push(Directive("Approved with Tab."));
            }
            steps.push(Results);
        }
        _ => return None,
    }
    steps.push(Gate("result"));
    Some(steps)
}
