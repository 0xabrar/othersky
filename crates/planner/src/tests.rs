use super::*;
use backend::{decode, jpeg};
use std::io::{Read, Write};
use std::net::TcpListener;

fn planner() -> Planner {
    Planner::plan(
        "goal".into(),
        &Options {
            planner: true,
            ..Default::default()
        },
    )
}
fn frame() -> Picture {
    Picture {
        size: [2, 2],
        epoch: 1,
        pixels: Arc::from([100, 100, 100, 100, 128, 128]),
    }
}
fn start(p: &mut Planner, t: Instant) -> Review {
    p.see(&frame(), 1, t).expect("due")
}
fn event(item: Value) -> String {
    format!(
        "data: {}\r\n\r\n",
        json!({"type":"response.output_item.done","item":item})
    )
}
const END: &str =
    "data: {\"type\":\"response.completed\",\"response\":{\"status\":\"completed\"}}\n\n";
fn function(name: &str, args: Value, id: &str) -> String {
    event(json!({"type":"function_call","name":name,"call_id":id,"arguments":args.to_string()}))
}
fn stream(name: &str, text: &str) -> String {
    function(name, json!({"text":text,"memory":"note"}), "call") + END
}
fn result(r: Review, name: &str, text: &str) -> Reviewed {
    let call = decode(stream(name, text).as_bytes(), r.active).expect("valid call");
    r.finish(Some(call))
}
fn direct(p: &mut Planner, t: Instant) {
    let r = start(p, t);
    let orders = p.apply(result(r, "set_directive", "Look"), 1);
    assert_eq!(
        orders[0].typed().as_deref(),
        Some("[Planner] Directive: Look")
    );
    p.sent(&orders[0], "event".into(), t);
}
fn action() -> Request {
    Request::Act(Action::Type("private".into()))
}

#[test]
fn receipt_never_revives_old_work() {
    let t = Instant::now();
    let mut p = planner();
    direct(&mut p, t);
    let early = p.stamp();
    p.accepted("wrong");
    assert!(!p.allows(&p.stamp(), &action()));
    p.accepted("event");
    assert!(!p.allows(&early, &action()));
    let first = p.stamp();
    assert!(p.allows(&first, &action()));
    let r = start(&mut p, t + Duration::from_secs(15));
    let orders = p.apply(result(r, "message_skydive", "More detail"), 1);
    p.sent(&orders[0], "msg".into(), t);
    assert!(p.allows(&first, &action()));
    let r = start(&mut p, t + Duration::from_secs(30));
    let orders = p.apply(result(r, "set_directive", "Look again"), 1);
    p.sent(&orders[0], "next".into(), t);
    p.accepted("event");
    p.accepted("msg");
    assert!(!p.received());
    p.accepted("next");
    assert!(!p.allows(&first, &action()));
    assert!(p.allows(&p.stamp(), &action()));
    assert!(p.allows(&first, &Request::Act(Action::Release(None))));
}

#[test]
fn correction_cancels_review_and_late_result_cannot_clear_the_next_one() {
    let t = Instant::now();
    let mut p = planner();
    direct(&mut p, t);
    p.accepted("event");
    let stamp = p.stamp();
    let now = t + Duration::from_secs(15);
    let r = start(&mut p, now);
    assert!(p.see(&frame(), 1, now).is_none());
    assert!(matches!(p.correct("instead").as_slice(), [Order::Hold]));
    assert!(r.cancel.is_cancelled());
    assert!(!p.allows(&stamp, &action()));
    let next = start(&mut p, now);
    assert_eq!(next.context["task"]["updates"][0], "instead");
    assert!(p.apply(result(r, "finish_task", "Done"), 1).is_empty());
    assert!(!p.due(now + Duration::from_secs(100)));
    assert!(p.apply(result(next, "set_directive", "New"), 2).is_empty());
    assert!(p.see(&frame(), 2, now).is_none());
    assert!(p.due(now));
}

#[test]
fn stop_block_and_refusal_end_goal_even_with_inflight_work() {
    for reason in 0..3 {
        let t = Instant::now();
        let mut p = planner();
        direct(&mut p, t);
        p.accepted("event");
        let now = t + Duration::from_secs(15);
        let r = start(&mut p, now);
        let orders = match reason {
            0 => p.stop(),
            1 => {
                p.safety_started();
                assert!(!p.due(now));
                p.safety_finished(true)
            }
            _ => {
                p.confirmation_started();
                assert!(!p.due(now));
                p.confirmation_finished(false)
            }
        };
        assert!(matches!(orders.as_slice(), [Order::Hold]));
        assert!(p.apply(result(r, "set_directive", "Late"), 1).is_empty());
        p.resume();
        p.correct("answer");
        assert!(p.state() == &State::Stopped);
        assert!(!p.due(now));
    }
}

#[test]
fn each_step_failure_pauses_until_explicit_resume() {
    let t = Instant::now();
    let mut p = planner();
    direct(&mut p, t);
    let now = t + Duration::from_secs(15);
    for i in 0..2 {
        let r = start(&mut p, now);
        assert_eq!(p.apply(r.finish(None), 1).len(), usize::from(i == 0));
        assert!(p.state() == &State::Paused);
        assert!(!p.due(now + Duration::from_secs(100)));
        p.resume();
    }
}

#[test]
fn late_report_prevents_finish_and_question_holds_until_answer() {
    let t = Instant::now();
    let mut p = planner();
    direct(&mut p, t);
    p.report("[To Planner] update", false, t);
    assert!(!p.due(t + Duration::from_secs(4)));
    let now = t + Duration::from_secs(5);
    let r = start(&mut p, now);
    p.report("[To Planner] blocked", true, now);
    assert!(p.apply(result(r, "finish_task", "Done"), 1).is_empty());
    let r = start(&mut p, now);
    assert!(matches!(
        p.apply(result(r, "ask_user", "Which?"), 1).as_slice(),
        [Order::Hold, Order::Ask(_)]
    ));
    assert_eq!(p.status().question.as_deref(), Some("Which?"));
    p.resume();
    assert!(!p.due(now));
    p.correct("second");
    let r = start(&mut p, now);
    assert_eq!(r.context["task"]["goal"], "goal");
    assert_eq!(r.context["task"]["updates"][0], "second");
    assert!(matches!(
        p.apply(result(r, "finish_task", "Done"), 1).as_slice(),
        [Order::Finished(_)]
    ));
    assert!(!p.due(now));
}

#[test]
fn bounded_private_history() {
    let mut p = planner();
    let t = Instant::now();
    for i in 0..20 {
        let report = format!("[To Planner] {i}{}", "é".repeat(600));
        p.report(&report, true, t);
        p.report(&report, false, t);
        p.report(&"x".repeat(300), false, t);
        p.record(&action(), true);
    }
    let r = start(&mut p, t);
    let progress = &r.context["task"]["progress"];
    assert_eq!(progress["reports"].as_array().unwrap().len(), 16);
    assert_eq!(progress["new_reports"], 20);
    assert_eq!(
        progress["observations"][0]["label"].as_str().unwrap().len(),
        256
    );
    assert_eq!(p.latest_report().unwrap().chars().count(), 512);
    assert!(!r.context.to_string().contains("private"));
}

#[test]
fn strict_decisions() {
    let valid = json!({"text":"é".repeat(480),"memory":"x".repeat(1600)});
    let accepts = |name, args, id: &str, active| {
        decode((function(name, args, id) + END).as_bytes(), active).is_some()
    };
    assert!(accepts(
        "set_directive",
        valid.clone(),
        &"é".repeat(128),
        false
    ));
    for id in ["", "a b", "a\t", "a\u{2003}"] {
        assert!(!accepts("set_directive", valid.clone(), id, true));
    }
    assert!(!accepts(
        "set_directive",
        valid.clone(),
        &"é".repeat(129),
        true
    ));
    for text in [" ", "x\ny", "a\u{2028}b", "a\u{2029}", "@ff", "\u{7f}"] {
        assert!(!accepts(
            "ask_user",
            json!({"memory":"","text":text}),
            "c",
            false
        ));
    }
    for args in [
        json!({"text":"x"}),
        json!({"memory":""}),
        json!({"memory":"","text":"a","queue":[]}),
        json!({"memory":"x".repeat(1601),"text":"x"}),
        json!({"memory":"","text":"x".repeat(481)}),
    ] {
        assert!(!accepts("ask_user", args, "c", true));
    }
    assert!(!accepts("set_plan", valid.clone(), "c", true));
    assert!(!accepts("message_skydive", valid.clone(), "c", false));
    assert!(!accepts("wait_for_update", valid, "c", true));
    assert!(!accepts(
        "wait_for_update",
        json!({"memory":""}),
        "c",
        false
    ));
    assert!(accepts("wait_for_update", json!({"memory":""}), "c", true));
}

#[test]
fn only_one_complete_call() {
    let call = function("ask_user", json!({"memory":"","text":"Question"}), "c");
    let good = call.clone() + END;
    for invalid in [
        call.clone(),
        END.into(),
        call.clone() + &good,
        good.clone() + END,
        good.replace("completed\"}}", "failed\"}}"),
        format!("data: {{\"type\":\"error\"}}\n{good}"),
        event(json!({"type":"message","role":"assistant","phase":"final_answer"})) + &good,
    ] {
        assert!(decode(invalid.as_bytes(), false).is_none());
    }
    let preamble = event(
        json!({"type":"message","role":"assistant","phase":"commentary","content":[{"type":"output_text","text":"Checking"}]}),
    );
    let reasoning = event(json!({"type":"reasoning","encrypted_content":"opaque"}));
    let call = decode((preamble + &reasoning + &good).as_bytes(), false).unwrap();
    assert_eq!(call.exchange[0]["encrypted_content"], "opaque");
    assert_eq!(call.exchange[2]["call_id"], "c");
}

#[test]
fn jpeg_scales_both_orientations_and_checks_planes() {
    for size in [[3200, 20], [20, 3200]] {
        let picture = Picture {
            size,
            epoch: 1,
            pixels: vec![128; 96000].into(),
        };
        let image = image::load_from_memory(&jpeg(&picture).unwrap()).unwrap();
        assert_eq!([image.width(), image.height()], size.map(|v| v / 2));
    }
    assert!(
        jpeg(&Picture {
            size: [4, 4],
            ..frame()
        })
        .is_none()
    );
}

struct Fake;
impl TokenSource for Fake {
    async fn token(&self) -> Option<Token> {
        Some(Token {
            bearer: "test".into(),
            account_id: Some("test-account".into()),
        })
    }
}
async fn local_review(r: Review, response: String) -> Reviewed {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/responses", listener.local_addr().unwrap());
    let server = tokio::task::spawn_blocking(move || {
        let (mut socket, _) = listener.accept().unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let mut buf = Vec::new();
        let mut chunk = [0; 4096];
        loop {
            let n = socket.read(&mut chunk).unwrap();
            assert!(n > 0);
            buf.extend_from_slice(&chunk[..n]);
            let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") else {
                continue;
            };
            let head = std::str::from_utf8(&buf[..pos])
                .unwrap()
                .to_ascii_lowercase();
            let len: usize = head
                .lines()
                .find_map(|l| l.strip_prefix("content-length: "))
                .unwrap()
                .parse()
                .unwrap();
            if buf.len() < pos + 4 + len {
                continue;
            }
            assert!(head.contains("authorization: bearer test"));
            assert!(head.contains("chatgpt-account-id: test-account"));
            let body: Value = serde_json::from_slice(&buf[pos + 4..]).unwrap();
            assert_eq!(body["model"], "gpt-6.3-astra");
            assert_eq!(body["tools"].as_array().unwrap().len(), 3);
            assert!(
                body["input"][0]["content"][1]["image_url"]
                    .as_str()
                    .unwrap()
                    .starts_with("data:image/jpeg;base64,/9j/")
            );
            break;
        }
        let _ = write!(
            socket,
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{}",
            response.len(),
            response
        );
    });
    let result = r.run_at(&Fake, &url).await;
    server.await.unwrap();
    result
}
#[tokio::test]
async fn fake_endpoint_and_stream_limit() {
    let t = Instant::now();
    let mut p = planner();
    let response = stream("set_directive", "Look");
    let r = local_review(
        start(&mut p, t),
        format!(":{}\n{response}", "x".repeat(1024 * 1024)),
    )
    .await;
    assert!(p.apply(r, 1).is_empty());
    assert!(p.state() == &State::Paused);
    p.resume();
    let r = local_review(start(&mut p, t), response).await;
    assert!(matches!(p.apply(r, 1).as_slice(), [Order::Directive(_)]));
}

#[test]
fn duplicate_and_wait_keep_the_receipt_and_memory() {
    let mut p = planner();
    let t = Instant::now();
    direct(&mut p, t);
    p.accepted("event");
    let stamp = p.stamp();
    let r = start(&mut p, t + Duration::from_secs(15));
    assert!(p.apply(result(r, "set_directive", "Look"), 1).is_empty());
    let r = start(&mut p, t + Duration::from_secs(30));
    let wait = function("wait_for_update", json!({"memory":""}), "wait") + END;
    assert!(
        p.apply(r.finish(decode(wait.as_bytes(), true)), 1)
            .is_empty()
    );
    assert!(p.allows(&stamp, &action()));
    let r = start(&mut p, t + Duration::from_secs(45));
    assert_eq!(r.context["task"]["memory"], "note");
    assert!(matches!(
        p.notes("new context".into()).as_slice(),
        [Order::Hold]
    ));
    assert!(r.cancel.is_cancelled());
    assert!(!p.allows(&stamp, &action()));
}
