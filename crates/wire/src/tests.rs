use super::*;
use Axis::*;
use othersky_core::*;
use serde_json::json;

fn parse(v: Value) -> Option<Request> {
    request("a", v["type"].as_str()?, &v, Some([800, 600]))
}

#[test]
fn answers_preserve_style_and_labels() {
    for (v, label, size, colour) in [
        (
            json!({"type":"computer.ink","tool":"text1","text":"@label here","points":["10,20"],"size":48,"color":" RED "}),
            true,
            Some(48.),
            Some([1., 0.25, 0.25, 0.92]),
        ),
        (
            json!({"type":"text1","text":"here","points":[[10,20]],"fontSize":10}),
            false,
            None,
            None,
        ),
        (
            json!({"type":"drawing.text1","text":"here","points":[{"x":"10","y":20}],"color":"#00ff0080"}),
            false,
            None,
            Some([0., 1., 0., 128. / 255.]),
        ),
    ] {
        assert_eq!(
            parse(v),
            Some(Request::Draw(Draw::Text {
                text: "here".into(),
                at: Some([At(10.), At(20.)]),
                label,
                size,
                colour
            }))
        )
    }
}
#[test]
fn signed_strings_are_steps_but_negative_numbers_are_positions() {
    for pen in 1..=7 {
        let tool = if pen == 1 {
            "pen".into()
        } else {
            format!("pen{pen}")
        };
        assert_eq!(
            parse(
                json!({"type":tool,"points":[[-1,"+2"],{"x":{"absolute":"-3"},"y":{"relative":4}}]})
            ),
            Some(Request::Draw(Draw::Stroke {
                pen,
                points: vec![[At(-1.), By(2.)], [At(-3.), By(4.)]],
                size: None,
                colour: None
            }))
        );
    }
}
#[test]
fn legacy_shapes() {
    for kind in [
        "drawing.text",
        "annotation.text",
        "annotations.text",
        "label",
        "text1",
    ] {
        assert!(matches!(
            parse(json!({"type":kind,"origin":[1,2],"title":"here"})),
            Some(Request::Draw(Draw::Shape {
                shape: Shape::Text { size: 22., .. },
                ..
            }))
        ))
    }
    for mut v in [
        json!({"from":[5,6],"to":"-2,-3"}),
        json!({"origin":[3,3],"size":{"width":2,"height":3}}),
        json!({"x":3,"y":3,"w":2,"h":3}),
    ] {
        v["type"] = json!("drawing.rect");
        v["style"] = json!({"stroke":"#ff0000","width":600});
        assert_eq!(
            parse(v),
            Some(Request::Draw(Draw::Shape {
                id: None,
                shape: Shape::Box([3., 3., 2., 3.]),
                colour: Some([1., 0., 0., 0.92]),
                width: 512.,
                label: None
            }))
        )
    }
}
#[test]
fn malformed_commands_fail_individually() {
    for v in [
        json!({"type":"computer.click","count":4}),
        json!({"type":"computer.drag","to":{}}),
        json!({"type":"computer.move","x":"-3"}),
        json!({"type":"pen","points":[]}),
        json!({"type":"pen","size":1601,"points":[[1,2]]}),
        json!({"type":"computer.ink","tool":"text1","text":" "}),
        json!({"type":"arc","center":[1,2],"end_degrees":721}),
        json!({"type":"computer.text","text":"\0"}),
        json!({"type":"unknown.text","text":"x","at":[1,2]}),
    ] {
        assert_eq!(parse(v), None)
    }
}
#[test]
fn desktop_aliases() {
    for (v, a) in [
        (
            json!({"type":"computer.scroll","y":-100}),
            Action::Scroll {
                at: [Stay; 2],
                right: 0,
                down: 2,
            },
        ),
        (
            json!({"type":"computer.scroll","x":4,"delta_y":1,"dx":-900}),
            Action::Scroll {
                at: [At(4.), Stay],
                right: 10,
                down: -1,
            },
        ),
        (
            json!({"type":"computer.drag","x":{"relative":2}}),
            Action::Drag {
                from: [Stay; 2],
                to: Some([By(2.), Stay]),
                button: Button::Left,
            },
        ),
        (
            json!({"type":"computer.click","clicks":2}),
            Action::Click {
                at: [Stay; 2],
                button: Button::Left,
                times: 2,
            },
        ),
        (
            json!({"type":"computer.hold","character":"LEFT"}),
            Action::Hold(Held::Key("left".into())),
        ),
        (
            json!({"type":"computer.wait","ms":9000}),
            Action::Wait(std::time::Duration::from_secs(2)),
        ),
    ] {
        assert_eq!(parse(v), Some(Request::Act(a)))
    }
}
#[test]
fn one_ready_per_id() {
    let mut r = Reader::default();
    let batch=json!({"type":"computer.commands","updates":[{"op":"begin","command_id":"a"},{"op":"delta","command_id":"a"},{"op":"ready","command_id":"a","command":{"type":"unknown"}},{"op":"ready","command_id":"b","command":{"type":"computer.stop"}}]}).to_string();
    assert_eq!(
        r.read(&batch),
        Ok(Incoming::Commands(vec![
            Update::Begun { id: "a".into() },
            Update::Ready(Err(BadCommand { id: "a".into() })),
            Update::Ready(Ok(Command {
                id: "b".into(),
                request: Request::Hangup
            }))
        ]))
    );
    assert_eq!(r.read(&batch), Ok(Incoming::Commands(vec![])));
    assert_eq!(
        r.read(r#"{"type":"computer.commands","updates":[{"op":"ready"}]}"#),
        Err(Broken)
    );
}
#[test]
fn only_startup_errors_are_fatal() {
    let mut r = Reader::default();
    for fatal in [true, false] {
        assert!(
            matches!(r.read(r#"{"type":"error"}"#),Ok(Incoming::Error{fatal:f,..}) if f==fatal)
        );
        r.read(r#"{"type":"session.created"}"#).unwrap();
    }
}
fn layout(size: [u32; 2], desktop: [i32; 4]) -> Layout {
    Layout {
        epoch: 1,
        size,
        screen: othersky_core::Screen {
            id: "shown".into(),
            name: "shown".into(),
            desktop,
        },
    }
}
#[test]
fn service_envelopes() {
    let layout = layout([100, 200], [0, 0, 100, 200]);
    let body = Offer {
        layout: &layout,
        abilities: othersky_core::Abilities::X11,
        own_pointer: true,
        options: &Options::default(),
        planner: false,
    }
    .body("offer");
    assert_eq!(
        body["transport"],
        json!({"type":"webrtc","dcid":0,"sdp":"offer"})
    );
    assert_eq!(body["session"]["computer"]["platform"], "macos");
    assert_eq!(
        body["session"]["computer"]["drawing"]["supported"],
        json!(["ink", "annotations.clear"])
    );
    let (id, msg) = typed(" hello ");
    let v: Value = serde_json::from_str(&msg).unwrap();
    assert_eq!(v["event_id"], id);
    assert_ne!(v["submission_id"], id);
    assert_eq!(v["text"], "hello");
    assert!(results(&[], &[], 0).is_none());
    let v: Value =
        serde_json::from_str(&results(&[("a".into(), Outcome::Failed)], &[], 9).unwrap()).unwrap();
    assert_eq!(
        v["results"],
        json!([{"command_id":"a","timestamp":9,"status":"failed","code":"execution_failed"}])
    );
}

#[test]
fn the_context_places_the_shared_screen_in_the_picture() {
    let layout = layout([1280, 720], [-1920, 40, 1920, 1080]);
    for share in [Share::Primary, Share::One("shown".into())] {
        let options = Options {
            share,
            ..Options::default()
        };
        let body = Offer {
            layout: &layout,
            abilities: othersky_core::Abilities::X11,
            own_pointer: true,
            options: &options,
            planner: false,
        }
        .body("offer");
        let context = body["session"]["context"].as_str().unwrap();
        assert!(context.contains(
            "\n- The picture is 1280x720 pixels. Screens as [left, top, width, height]: screen 1 [0, 0, 1280, 720].\n"
        ));
    }
}

#[test]
fn the_offer_explains_limits() {
    let layout = layout([100, 100], [0, 0, 100, 100]);
    let body = Offer {
        layout: &layout,
        abilities: othersky_core::Abilities::X11,
        own_pointer: true,
        options: &Options::default(),
        planner: false,
    }
    .body_with_sky("offer", Some([32., 41.]));
    let context = body["session"]["context"].as_str().unwrap();
    for s in [
        "[0, 0, 100, 100]",
        "(32,41)",
        "Terminals",
        "Personal and Account pages",
        "sliders",
    ] {
        assert!(context.contains(s), "{s}")
    }
    assert!(!context.contains('{'), "a place was left open");
}

#[test]
fn an_outline_never_holds_what_was_said() {
    let v = serde_json::json!({
        "type": "computer.card", "text": "Dear Sam", "color": "white", "fill": "see you at 5",
        "points": ["5,5", "6,6"], "size": 24, "style": {"background": "#ffffff", "title": "Rent"},
    });
    let line = super::outline(&v, "");
    for private in ["Sam", "see you", "Rent"] {
        assert!(!line.contains(private), "{line}");
    }
    for useful in [
        "computer.card",
        "color:white",
        "background:#ffffff",
        "size:24",
        "[2 x text]",
    ] {
        assert!(line.contains(useful), "{line}");
    }
}

#[test]
fn the_background_as_the_live_service_sends_it() {
    let v = serde_json::json!({"type":"computer.ink","tool":"bg","gesture":"text","points":[],"color":"white"});
    let drawn = super::drawing::parse("computer.ink", &v, None);
    assert!(matches!(
        drawn,
        Some(othersky_core::Draw::Backing {
            colour: Some([1., 1., 1., _]),
            ahead: false
        })
    ));
}

#[test]
fn a_question_as_the_live_service_asks_it() {
    let v = serde_json::json!({"type":"computer.confirm","action":"Send this email?","at":[875.0,689.0],"ms":5000.0});
    let Some(Request::Ask(q)) = super::request("a", "computer.confirm", &v, None) else {
        panic!()
    };
    assert_eq!(
        (q.title.as_str(), q.detail.as_str()),
        ("Send this email?", "")
    );
    assert_eq!(q.about, Some([875., 689.]));
}
