use super::*;
use serde_json::{Value, json};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

#[derive(Default)]
struct Trace {
    inbox: Option<Inbox>,
    sink: Option<MicrophoneSink>,
    messages: Vec<Value>,
    events: Vec<Event>,
    calls: Vec<&'static str>,
    actions: Vec<(String, Arc<AtomicBool>)>,
    frames: Vec<u64>,
    shares: Vec<Share>,
    /// The test posts the layout itself.
    waits: bool,
    reviewed: Arc<tokio::sync::Notify>,
    /// When the person last moved the mouse, and last clicked or pressed a key.
    person: (Option<Instant>, Option<Instant>),
}
#[derive(Clone, Default)]
struct Fake(Arc<Mutex<Trace>>);
impl Fake {
    fn call(&self, name: &'static str) {
        self.0.lock().unwrap().calls.push(name)
    }
    fn count(&self, name: &str) -> usize {
        self.0
            .lock()
            .unwrap()
            .calls
            .iter()
            .filter(|s| **s == name)
            .count()
    }
    fn inbox(&self) -> Inbox {
        self.0.lock().unwrap().inbox.clone().unwrap()
    }
    fn post(&self, s: Signal) {
        self.inbox().post(s)
    }
    fn microphone_block(&self) {
        let mut trace = self.0.lock().unwrap();
        if let Some(send) = &trace.sink {
            send(&[1; 960]);
            trace.calls.push("voice");
        }
    }
    fn event(&self, e: Event) -> bool {
        self.0.lock().unwrap().events.contains(&e)
    }
    fn commands(&self, cs: &[(&str, Value)]) {
        let updates: Vec<_> = cs
            .iter()
            .map(|(id, c)| json!({"op":"ready","command_id":id,"command":c}))
            .collect();
        self.post(Signal::Text(
            json!({"type":"computer.commands","updates":updates}).to_string(),
        ))
    }
    fn results(&self) -> Vec<(String, bool)> {
        let state = self.0.lock().unwrap();
        state
            .messages
            .iter()
            .filter_map(|v| v["results"].as_array())
            .flatten()
            .map(|v| {
                (
                    v["command_id"].as_str().unwrap().into(),
                    v["status"] == "succeeded",
                )
            })
            .collect()
    }
    fn landed(&self, id: &str) {
        self.post(Signal::Landed {
            id: id.into(),
            held: vec![],
            success: true,
        })
    }
    async fn ready(&self) {
        self.post(Signal::Text(r#"{"type":"session.created"}"#.into()));
        settle().await
    }
    async fn deliver(&self, epoch: u64) {
        self.post(Signal::Picture(Picture {
            epoch,
            size: [4, 4],
            pixels: vec![0; 24].into(),
        }));
        settle().await;
        advance(100).await;
        let serial = *self.0.lock().unwrap().frames.last().unwrap();
        self.post(Signal::Delivered {
            serial,
            success: true,
        });
        settle().await
    }
}
struct NoToken;
impl othersky_planner::TokenSource for NoToken {
    async fn token(&self) -> Option<othersky_planner::Token> {
        None
    }
}
impl Accounts for Fake {
    fn check_login(&mut self, inbox: Inbox) {
        inbox.post(Signal::SignedIn);
    }

    fn review(&mut self, review: othersky_planner::Review, inbox: Inbox) {
        self.call("review");
        let me = self.clone();
        tokio::spawn(async move {
            let result = review.run(&NoToken).await;
            inbox.post(Signal::Reviewed(Box::new(result)));
            me.call("reviewed");
            me.0.lock().unwrap().reviewed.notify_one();
        });
    }
    fn refresh(&mut self) {
        self.call("refresh")
    }
    fn sign_in(&mut self, _: CancellationToken) {
        self.call("login")
    }
    fn sign_out(&mut self) {
        self.call("logout")
    }
    fn offer(&mut self, _: Value, _: Inbox) {
        self.call("offer")
    }
}
impl Wake for Fake {
    fn listen(&mut self, _: Option<[String; 2]>, _: &str) {
        self.call("listen")
    }
}
impl Link for Fake {
    fn open(&mut self, _: bool, _: Inbox) {
        self.call("open")
    }
    fn answer(&mut self, _: String) {
        self.call("answer")
    }
    fn send(&mut self, text: String) -> bool {
        let v: Value = serde_json::from_str(&text).unwrap();
        if v["type"] == "input.text.append" {
            self.call("typed")
        }
        self.0.lock().unwrap().messages.push(v);
        true
    }
    fn picture(&mut self, serial: u64, _: Picture) {
        self.0.lock().unwrap().frames.push(serial)
    }
    fn microphone(&self) -> MicrophoneSink {
        Box::new(|block| assert_eq!(block, [1; 960]))
    }
    fn computer_sound(&mut self, _: Vec<i16>) {
        self.call("computer")
    }
    fn close(&mut self) -> std::pin::Pin<Box<dyn Future<Output = ()> + Send>> {
        self.call("close");
        Box::pin(std::future::pending())
    }
}
fn layout(epoch: u64) -> Layout {
    Layout {
        epoch,
        size: [4, 4],
        screen: Screen {
            id: "screen".into(),
            name: "screen".into(),
            desktop: [0, 0, 4, 4],
        },
    }
}
impl Senses for Fake {
    fn transmit(&mut self, sink: Option<MicrophoneSink>) {
        self.0.lock().unwrap().sink = sink;
    }
    fn devices(&mut self) {
        self.call("devices")
    }
    fn start(&mut self, options: &Options, inbox: Inbox) {
        let mut trace = self.0.lock().unwrap();
        trace.inbox = Some(inbox.clone());
        trace.shares.push(options.share.clone());
        if !trace.waits {
            inbox.post(Signal::Layout(layout(1)));
        }
    }
    fn apply(&mut self, _: &Options) {
        self.call("apply")
    }
    fn play(&mut self, _: Vec<i16>) {
        self.call("play")
    }
    fn quiet(&mut self) {
        self.call("quiet")
    }
    fn stop(&mut self) {
        self.0.lock().unwrap().sink = None;
        self.call("stop")
    }
}
impl Hands for Fake {
    fn start(&mut self, inbox: Inbox) {
        inbox.post(Signal::Abilities(Abilities::X11))
    }
    fn person(&mut self) -> (Option<Instant>, Option<Instant>) {
        self.0.lock().unwrap().person
    }
    fn run(&mut self, id: String, _: Action, _: Layout, _: Pace, go: Arc<AtomicBool>, _: Inbox) {
        self.0.lock().unwrap().actions.push((id, go));
        self.call("act")
    }
    fn let_go(&mut self) {
        self.call("release")
    }
}
impl Ink for Fake {
    fn layout(&mut self, _: Layout, keep: bool) {
        if keep {
            self.call("keep")
        }
    }
    fn begin_request(&mut self) {
        self.call("request")
    }
    fn draw(&mut self, d: Draw) -> Option<Draw> {
        Some(d)
    }
}
async fn settle() {
    for _ in 0..8 {
        tokio::task::yield_now().await
    }
}
async fn advance(ms: u64) {
    time::advance(Duration::from_millis(ms)).await;
    settle().await
}
struct Input(UnboundedSender<(Intent, AnswerBy)>);
impl Input {
    fn send(&self, i: Intent) -> Result<(), ()> {
        self.0.send((i, AnswerBy::TabOrClick)).map_err(|_| ())
    }
}
async fn setup() -> (Fake, Input, UnboundedSender<Notice>) {
    let f = Fake::default();
    let boxed = || Box::new(f.clone());
    let parts = Parts {
        link: boxed(),
        hands: boxed(),
        senses: boxed(),
        ink: boxed(),
    };
    let (tx, rx) = mpsc::unbounded_channel();
    let (updates, notices) = mpsc::unbounded_channel();
    let out = f.clone();
    let driver = Driver::new(
        parts,
        boxed(),
        Options::default(),
        Box::new(move |e| out.0.lock().unwrap().events.push(e)),
    );
    tokio::spawn(driver.run(rx, notices));
    let tx = Input(tx);
    tx.send(Intent::Start).unwrap();
    settle().await;
    (f, tx, updates)
}
fn press() -> Value {
    json!({"type":"computer.press","key":"enter"})
}
fn ask() -> Value {
    json!({"type":"computer.confirm","title":"Continue?"})
}
fn click() -> Value {
    json!({"type":"computer.click","x":1})
}

#[tokio::test(start_paused = true)]
async fn channel_open_is_not_ready() {
    let (f, _tx, _) = setup().await;
    f.post(Signal::Open);
    f.commands(&[("a", press())]);
    settle().await;
    assert_eq!(f.count("act"), 0);
    assert!(f.event(Event::Trouble(Trouble::Lost)));
    assert_eq!(f.count("close"), 1);
}
#[tokio::test(start_paused = true)]
async fn run_in_order_once_then_acknowledge_hangup() {
    let (f, _tx, _) = setup().await;
    f.ready().await;
    f.commands(&[
        ("a", press()),
        ("b", json!({"type":"unknown"})),
        ("a", press()),
        ("c", json!({"type":"computer.hangup"})),
    ]);
    settle().await;
    assert_eq!(f.count("act"), 1);
    assert!(f.results().is_empty());
    f.landed("a");
    f.landed("a");
    settle().await;
    assert_eq!(
        f.results(),
        [("a".into(), true), ("b".into(), false), ("c".into(), true)]
    );
    assert_eq!(f.count("close"), 1);
}
#[tokio::test(start_paused = true)]
async fn cancel_in_batch_never_opens_question() {
    let (f, _tx, _) = setup().await;
    f.ready().await;
    f.commands(&[
        ("a", ask()),
        ("b", press()),
        (
            "c",
            json!({"type":"computer.confirm.cancel","confirm_id":"a"}),
        ),
    ]);
    settle().await;
    assert!(
        !f.0.lock()
            .unwrap()
            .events
            .iter()
            .any(|e| matches!(e, Event::Ask(_)))
    );
    assert_eq!(
        f.results(),
        [("a".into(), false), ("b".into(), false), ("c".into(), true)]
    );
    assert_eq!(f.count("act"), 0);
}
#[tokio::test(start_paused = true)]
async fn only_matching_answer_allows_work() {
    let (f, tx, _) = setup().await;
    f.ready().await;
    f.commands(&[("a", ask()), ("b", press())]);
    settle().await;
    for id in ["wrong", "a"] {
        tx.send(Intent::Answer {
            id: id.into(),
            yes: true,
        })
        .unwrap();
        settle().await;
        assert_eq!(f.count("act"), usize::from(id == "a"))
    }
    assert!(f.event(Event::AskOver("a".into())));
    // The question ends, and the yes is said in words, once.
    assert_eq!(f.results(), [("a".into(), false)]);
    let state = f.0.lock().unwrap();
    let said = state
        .messages
        .iter()
        .filter(|m| m["type"] == "input.text.append");
    assert_eq!(said.count(), 1);
}
#[tokio::test(start_paused = true)]
async fn silence_rejects_even_work_still_streaming() {
    let (f, _tx, _) = setup().await;
    f.ready().await;
    f.commands(&[("a", ask()), ("b", press())]);
    f.post(Signal::Text(
        r#"{"type":"computer.commands","updates":[{"op":"begin","command_id":"c"}]}"#.into(),
    ));
    settle().await;
    advance(59900).await;
    assert!(f.results().is_empty());
    advance(100).await;
    f.commands(&[("c", press()), ("d", press())]);
    settle().await;
    assert_eq!(
        f.results(),
        [
            ("a".into(), false),
            ("b".into(), false),
            ("c".into(), false),
            ("d".into(), false)
        ]
    );
    assert_eq!(f.count("act"), 0);
}
#[tokio::test(start_paused = true)]
async fn movement_waits_and_old_epochs_cannot_click() {
    let (f, tx, _) = setup().await;
    f.ready().await;
    f.commands(&[("early", click())]);
    f.deliver(1).await;
    f.post(Signal::Motion);
    f.commands(&[("a", click())]);
    settle().await;
    assert!(f.event(Event::Yielding(true)));
    advance(1400).await;
    assert_eq!(f.count("act"), 0);
    advance(100).await;
    assert_eq!(f.count("act"), 1);
    f.landed("a");
    f.commands(&[("b", ask()), ("c", click())]);
    settle().await;
    f.post(Signal::Layout(layout(2)));
    f.deliver(2).await;
    tx.send(Intent::Answer {
        id: "b".into(),
        yes: true,
    })
    .unwrap();
    settle().await;
    assert_eq!(
        f.results(),
        [
            ("early".into(), false),
            ("a".into(), true),
            ("b".into(), false),
            ("c".into(), false)
        ]
    );
    advance(2100).await;
    f.commands(&[("stale", click())]);
    settle().await;
    assert_eq!(f.count("act"), 1);
}
#[tokio::test(start_paused = true)]
async fn halt_and_stop_interrupt_without_network_completion() {
    let (f, tx, _) = setup().await;
    f.ready().await;
    f.commands(&[("a", press()), ("b", press())]);
    settle().await;
    tx.send(Intent::Halt).unwrap();
    settle().await;
    assert!(!f.0.lock().unwrap().actions[0].1.load(Ordering::Acquire));
    assert_eq!(f.count("close"), 0);
    f.landed("a");
    advance(50).await;
    f.commands(&[("c", press())]);
    settle().await;
    assert_eq!(
        f.results(),
        [
            ("a".into(), false),
            ("b".into(), false),
            ("c".into(), false)
        ]
    );
    assert_eq!(f.count("act"), 1);
    tx.send(Intent::Say("again".into())).unwrap();
    settle().await;
    f.commands(&[("d", press())]);
    settle().await;
    assert_eq!(f.count("act"), 2);
    let now = Instant::now();
    tx.send(Intent::Stop).unwrap();
    settle().await;
    assert!(now.elapsed() < Duration::from_millis(100));
    assert!(f.inbox().stop.is_cancelled());
    assert_eq!(f.count("stop"), 1);
    assert_eq!(f.count("close"), 1);
    assert_eq!(f.count("release"), 2);
}
#[test]
fn the_log_names_trouble_without_the_words_of_the_service() {
    assert_eq!(kind(&Trouble::Quiet(3)), "Quiet(3)");
    assert_eq!(kind(&Trouble::Lost), "Lost");
    assert_eq!(kind(&Trouble::AllowanceUsedUp), "Account");
    assert_eq!(kind(&Trouble::Blocked("private".into())), "Blocked");
    assert_eq!(kind(&Trouble::Refused(Some("private".into()))), "Refused");
}
#[tokio::test(start_paused = true)]
async fn mute_reconnect_and_quiet() {
    let (f, tx, _) = setup().await;
    tx.send(Intent::Say("task".into())).unwrap();
    settle().await;
    assert_eq!(f.count("typed"), 0);
    f.microphone_block();
    assert_eq!(f.count("voice"), 0);
    f.ready().await;
    assert_eq!(f.count("typed"), 1);
    for m in [true, false] {
        tx.send(Intent::Mute(m)).unwrap();
        settle().await;
        f.microphone_block();
        f.post(Signal::Microphone(1.));
        f.post(Signal::SpeechStarted);
        settle().await
    }
    assert_eq!(f.count("voice"), 1);
    assert_eq!(f.count("request"), 2);
    let mut o = Options {
        pace: Pace::Easy,
        quiet_minutes: Some(1),
        ..Options::default()
    };
    tx.send(Intent::Apply(Box::new(o.clone()))).unwrap();
    settle().await;
    assert_eq!(f.count("apply"), 1);
    let old = f.inbox();
    o.share = Share::One("other".into());
    tx.send(Intent::Apply(Box::new(o))).unwrap();
    settle().await;
    assert!(old.stop.is_cancelled());
    // Notes belong to the screen they were on.
    assert_eq!(f.count("keep"), 0);
    assert!(!f.event(Event::Phase(Phase::Off)));
    assert_eq!(f.count("open"), 2);
    f.ready().await;
    assert_eq!(f.count("typed"), 1);
    advance(60000).await;
    assert_eq!(f.count("stop"), 2);
}
#[tokio::test(start_paused = true)]
async fn a_change_in_place_keeps_the_connection_and_what_waits_for_a_new_one() {
    let (f, tx, _) = setup().await;
    f.ready().await;
    let apply = |planner, computer_sound| {
        let options = Options {
            planner,
            computer_sound,
            ..Options::default()
        };
        tx.send(Intent::Apply(Box::new(options))).unwrap()
    };
    let sound = || f.post(Signal::ComputerSound(vec![1; 8]));
    let connection = f.inbox();
    apply(false, true);
    settle().await;
    sound();
    settle().await;
    assert_eq!(f.count("computer"), 1);
    apply(false, false);
    settle().await;
    sound();
    settle().await;
    assert_eq!(f.count("computer"), 1);
    assert!(!connection.stop.is_cancelled());
    assert_eq!(f.count("open"), 1);
    // The person is talking, so the new connection waits. The switch doesn't.
    f.post(Signal::Talking(true));
    settle().await;
    apply(true, false);
    settle().await;
    apply(true, true);
    settle().await;
    assert!(!connection.stop.is_cancelled());
    sound();
    settle().await;
    assert_eq!(f.count("computer"), 2);
    assert_eq!(f.count("open"), 1);
    // And it doesn't bring the old choice back.
    f.post(Signal::Talking(false));
    advance(6000).await;
    assert!(connection.stop.is_cancelled());
    assert_eq!(f.count("open"), 2);
    f.ready().await;
    sound();
    settle().await;
    assert_eq!(f.count("computer"), 3);
}
#[tokio::test(start_paused = true)]
async fn muting_in_the_middle_of_a_word_does_not_hold_back_a_new_connection() {
    let (f, tx, _) = setup().await;
    f.ready().await;
    f.post(Signal::Talking(true));
    settle().await;
    tx.send(Intent::Mute(true)).unwrap();
    f.post(Signal::Talking(false));
    settle().await;
    tx.send(Intent::Apply(Box::new(Options {
        planner: true,
        ..Options::default()
    })))
    .unwrap();
    advance(6000).await;
    assert_eq!(f.count("open"), 2);
}
#[tokio::test(start_paused = true)]
async fn thinking_and_instructions_take_effect_at_once_and_once_each() {
    let (f, tx, _) = setup().await;
    f.ready().await;
    f.post(Signal::Talking(true));
    f.commands(&[("key", press())]);
    settle().await;
    let apply = |options: &Options| tx.send(Intent::Apply(Box::new(options.clone()))).unwrap();
    let mut options = Options {
        thinking: Thinking::High,
        ..Options::default()
    };
    apply(&options);
    settle().await;
    assert_eq!((f.count("open"), f.count("keep")), (2, 1));
    f.ready().await;
    options.instructions = "Keep it short.".into();
    apply(&options);
    settle().await;
    assert_eq!((f.count("open"), f.count("keep")), (3, 2));
    // The same again, and what works in place, change nothing about the session.
    f.ready().await;
    options.read_aloud = !options.read_aloud;
    apply(&options);
    apply(&options);
    advance(20_000).await;
    assert_eq!(f.count("open"), 3);
    assert!(!f.event(Event::Phase(Phase::Off)));
    // While it is off, a change starts nothing.
    tx.send(Intent::Stop).unwrap();
    options.thinking = Thinking::Low;
    apply(&options);
    advance(1000).await;
    assert_eq!(f.count("open"), 3);
}
#[tokio::test(start_paused = true)]
async fn another_screen_takes_effect_at_once_whatever_it_is_doing() {
    let (f, tx, _) = setup().await;
    f.ready().await;
    f.deliver(1).await;
    tx.send(Intent::Mute(true)).unwrap();
    f.commands(&[("click", click()), ("next", click())]);
    settle().await;
    assert_eq!(f.count("act"), 1);
    let old = f.inbox();
    let other = Share::One("other".into());
    tx.send(Intent::Apply(Box::new(Options {
        share: other.clone(),
        ..Options::default()
    })))
    .unwrap();
    settle().await;
    // The click under way is over, and neither it nor what waited reaches the new screen.
    assert!(old.stop.is_cancelled());
    assert_eq!((f.count("stop"), f.count("close")), (1, 1));
    assert_eq!(f.count("open"), 2);
    assert_eq!(f.0.lock().unwrap().shares.last(), Some(&other));
    assert!(!f.event(Event::Phase(Phase::Off)));
    old.post(Signal::Landed {
        id: "click".into(),
        held: vec![],
        success: true,
    });
    f.ready().await;
    f.deliver(1).await;
    assert_eq!(f.count("act"), 1);
    f.microphone_block();
    assert_eq!(f.count("voice"), 0, "it stays muted");
}
#[tokio::test(start_paused = true)]
async fn account_and_phrases() {
    let (f, tx, n) = setup().await;
    for i in [
        Intent::SignIn,
        Intent::CancelSignIn,
        Intent::Refresh,
        Intent::SignOut,
        Intent::Apply(Box::new(Options {
            phrases: Some(["on".into(), "off".into()]),
            ..Options::default()
        })),
    ] {
        tx.send(i).unwrap()
    }
    settle().await;
    assert_eq!(f.count("login"), 1);
    assert_eq!(f.count("logout"), 1);
    assert_eq!(f.count("refresh"), 3);
    n.send(Notice::Heard(true)).unwrap();
    settle().await;
    assert!(f.event(Event::Heard { start: true }));
    assert_eq!(f.count("open"), 1);
    tx.send(Intent::Start).unwrap();
    settle().await;
    assert_eq!(f.count("open"), 2);
    n.send(Notice::Heard(false)).unwrap();
    settle().await;
    assert_eq!(f.count("stop"), 2);
}

#[tokio::test(start_paused = true)]
async fn typed_answer_or_correction() {
    for (s, yes) in [
        ("yes", true),
        ("yes, but wait", false),
        ("use the other one", false),
    ] {
        let (f, tx, _) = setup().await;
        f.ready().await;
        f.commands(&[("question", ask()), ("next", press())]);
        settle().await;
        tx.send(Intent::Say(s.into())).unwrap();
        settle().await;
        assert_eq!(f.results()[0], ("question".into(), false));
        assert_eq!(f.count("act"), usize::from(yes));
    }
}

#[tokio::test(start_paused = true)]
async fn refusal_warns_once_per_request() {
    let (f, tx, _) = setup().await;
    f.ready().await;
    for id in ["1", "2", "3"] {
        if id == "3" {
            tx.send(Intent::Say("again".into())).unwrap();
            settle().await
        }
        f.commands(&[(id, press())]);
        settle().await;
        f.post(Signal::Refused {
            id: id.into(),
            reason: OffLimits::Terminal,
        });
        settle().await;
    }
    assert_eq!(f.results().len(), 3);
    assert!(f.results().iter().all(|(_, ok)| !*ok));
    assert_eq!(
        f.0.lock()
            .unwrap()
            .events
            .iter()
            .filter(|e| matches!(e, Event::Trouble(Trouble::OffLimits(_))))
            .count(),
        2
    );
}

#[tokio::test(start_paused = true)]
async fn it_holds_still_while_the_person_types_to_it() {
    let (f, tx, _) = setup().await;
    f.ready().await;
    tx.send(Intent::Typing(true)).unwrap();
    f.commands(&[("key", press())]);
    settle().await;
    advance(5000).await;
    assert_eq!(f.count("act"), 0);
    tx.send(Intent::Typing(false)).unwrap();
    settle().await;
    assert_eq!(f.results(), [("key".into(), false)]);
    f.commands(&[("next", press())]);
    settle().await;
    assert_eq!(f.count("act"), 1);
    f.landed("next");
    // A field that nobody closes doesn't stop it for good.
    tx.send(Intent::Typing(true)).unwrap();
    f.commands(&[("later", press())]);
    settle().await;
    advance(59_000).await;
    assert_eq!(f.count("act"), 1);
    advance(1500).await;
    assert_eq!(f.count("act"), 2);
}

#[tokio::test(start_paused = true)]
async fn real_input_invalidates_waiting_typing() {
    let (f, _tx, _) = setup().await;
    f.ready().await;
    f.post(Signal::Motion);
    f.commands(&[
        ("key", press()),
        ("type", json!({"type":"computer.text","text":"x"})),
    ]);
    settle().await;
    assert!(f.event(Event::Yielding(true)));
    advance(1400).await;
    f.post(Signal::PersonInput);
    settle().await;
    advance(200).await;
    assert_eq!(f.results(), [("key".into(), false), ("type".into(), false)]);
    assert_eq!(f.count("act"), 0);
}

#[tokio::test(start_paused = true)]
async fn reconnect_waits_for_task_and_coalesces() {
    let (f, tx, _) = setup().await;
    f.ready().await;
    f.commands(&[("key", press())]);
    settle().await;
    f.landed("key");
    settle().await;
    for reply in [true, false] {
        tx.send(Intent::Apply(Box::new(Options {
            planner: true,
            read_aloud: reply,
            ..Options::default()
        })))
        .unwrap();
    }
    advance(9900).await;
    assert_eq!(f.count("open"), 1);
    advance(100).await;
    assert_eq!(f.count("open"), 2);
    f.ready().await;
    f.post(Signal::Text(
        r#"{"type":"computer.label.updated","text":"working"}"#.into(),
    ));
    settle().await;
    tx.send(Intent::Apply(Box::default())).unwrap();
    advance(12000).await;
    assert_eq!(f.count("open"), 2);
    f.commands(&[(
        "note",
        json!({"type":"computer.ink","tool":"text1","text":"Done"}),
    )]);
    settle().await;
    assert_eq!(f.count("open"), 3);
}
#[tokio::test(start_paused = true)]
async fn reconnect_waits_until_the_person_has_typed() {
    let (f, tx, _) = setup().await;
    f.ready().await;
    tx.send(Intent::Typing(true)).unwrap();
    settle().await;
    tx.send(Intent::Apply(Box::new(Options {
        planner: true,
        ..Options::default()
    })))
    .unwrap();
    advance(20_000).await;
    assert_eq!(f.count("open"), 1);
    tx.send(Intent::Typing(false)).unwrap();
    advance(1000).await;
    assert_eq!(f.count("open"), 2);
}
#[tokio::test(start_paused = true)]
async fn quiet_does_not_expire_while_asking() {
    let (f, tx, _) = setup().await;
    f.ready().await;
    tx.send(Intent::Apply(Box::new(Options {
        quiet_minutes: Some(1),
        ..Options::default()
    })))
    .unwrap();
    f.commands(&[("ask", ask())]);
    settle().await;
    advance(60000).await;
    assert!(f.event(Event::Trouble(Trouble::Unanswered)));
    assert_eq!(f.count("close"), 0);
    advance(60000).await;
    assert!(f.event(Event::Trouble(Trouble::Quiet(1))));
}
#[tokio::test(start_paused = true)]
async fn video_outage_does_not_answer_for_the_person() {
    for stalled in [false, true] {
        let (f, _tx, _) = setup().await;
        f.ready().await;
        f.deliver(1).await;
        f.commands(&[("ask", ask()), ("next", click())]);
        settle().await;
        if stalled {
            f.post(Signal::Unchanged);
        } else {
            f.post(Signal::CaptureFailed);
            f.post(Signal::CaptureFailed);
        }
        settle().await;
        advance(14000).await;
        if !stalled {
            f.post(Signal::CaptureFailed);
            settle().await;
        }
        advance(45000).await;
        assert!(f.results().is_empty());
        assert_eq!(f.count("close"), 0);
        advance(1000).await;
        assert!(f.event(Event::Trouble(Trouble::Unanswered)));
        assert_eq!(f.count("act"), 0);
    }
}

#[tokio::test(start_paused = true)]
async fn delivery_timeout_and_capture_outage() {
    for first in [true, false] {
        let (f, _tx, _) = setup().await;
        f.ready().await;
        if !first {
            f.deliver(1).await
        }
        for _ in 0..3 {
            f.post(Signal::CaptureFailed)
        }
        settle().await;
        if !first {
            assert_eq!(f.count("close"), 0);
            advance(10000).await;
            f.post(Signal::CaptureFailed);
            settle().await
        }
        assert!(f.event(Event::Trouble(Trouble::Screen)));
    }
    let (f, _tx, _) = setup().await;
    f.ready().await;
    f.deliver(1).await;
    advance(1000).await;
    f.post(Signal::Unchanged);
    settle().await;
    advance(4000).await;
    assert!(f.event(Event::Trouble(Trouble::Screen)));
}

#[tokio::test(start_paused = true)]
async fn failed_picture_transmissions_are_a_lost_connection() {
    let (f, _tx, _) = setup().await;
    f.ready().await;
    f.deliver(1).await;
    for serial in 2..=12 {
        f.post(Signal::Unchanged);
        settle().await;
        f.post(Signal::Delivered {
            serial,
            success: false,
        });
        settle().await;
        if serial < 12 {
            assert_eq!(f.count("close"), 0);
            advance(1000).await;
        }
    }
    assert!(f.event(Event::Trouble(Trouble::Lost)));
    assert_eq!(f.count("close"), 1);
}

#[tokio::test(start_paused = true)]
async fn planner_needs_typed_goal_and_retries_once() {
    let (f, tx, _) = setup().await;
    f.ready().await;
    tx.send(Intent::Apply(Box::new(Options {
        planner: true,
        ..Options::default()
    })))
    .unwrap();
    settle().await;
    f.ready().await;
    f.post(Signal::SpeechStarted);
    f.microphone_block();
    f.post(Signal::Microphone(1.));
    f.commands(&[("voice", press())]);
    settle().await;
    f.landed("voice");
    f.deliver(1).await;
    assert_eq!(f.count("voice"), 1);
    assert_eq!(f.count("act"), 1);
    assert_eq!(f.count("review"), 0);
    tx.send(Intent::Say("goal".into())).unwrap();
    settle().await;
    for n in 1..=2 {
        f.deliver(1).await;
        let reviewed = f.0.lock().unwrap().reviewed.clone();
        reviewed.notified().await;
        settle().await;
        assert_eq!(f.count("reviewed"), n);
        assert_eq!(f.event(Event::Trouble(Trouble::PlanPaused)), n == 2);
    }
    f.deliver(1).await;
    assert_eq!(f.count("review"), 2);
}

#[tokio::test(start_paused = true)]
async fn queued_cancel_beats_approval_and_preserves_earlier_commands() {
    let (f, tx, _) = setup().await;
    f.ready().await;
    f.commands(&[("first", press()), ("q", ask()), ("behind", press())]);
    settle().await;
    assert_eq!(f.count("act"), 1);
    f.landed("first");
    settle().await;
    f.post(Signal::Text(
        r#"{"type":"computer.confirm.cancel","command_id":"q"}"#.into(),
    ));
    tx.send(Intent::Answer {
        id: "q".into(),
        yes: true,
    })
    .unwrap();
    settle().await;
    assert_eq!(
        f.results(),
        [
            ("first".into(), true),
            ("q".into(), false),
            ("behind".into(), false)
        ]
    );
    assert_eq!(f.count("act"), 1);
}
#[tokio::test(start_paused = true)]
async fn targeted_cancel_precedes_ready() {
    let (f, _tx, _) = setup().await;
    f.ready().await;
    f.post(Signal::Text(
        r#"{"type":"computer.confirm.cancel","target_command_id":"q"}"#.into(),
    ));
    f.commands(&[("first", press()), ("q", ask()), ("behind", press())]);
    settle().await;
    f.landed("first");
    f.landed("behind");
    settle().await;
    assert_eq!(
        f.results(),
        [
            ("first".into(), true),
            ("q".into(), false),
            ("behind".into(), true)
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn safety_block_cancels_locally_without_echoing_halt() {
    let (f, _tx, _) = setup().await;
    f.ready().await;
    f.commands(&[("a", ask()), ("b", press())]);
    settle().await;
    f.post(Signal::Text(
        r#"{"type":"computer.safety.finished","outcome":"blocked"}"#.into(),
    ));
    settle().await;
    assert_eq!(f.results(), [("a".into(), false), ("b".into(), false)]);
    assert!(
        !f.0.lock()
            .unwrap()
            .messages
            .iter()
            .any(|m| m["type"] == "audio_clear")
    );
    assert_eq!(f.count("act"), 0);
}

#[tokio::test(start_paused = true)]
async fn cursor_events_precede_landing_and_task_end_releases() {
    let (f, _tx, _notices) = setup().await;
    f.ready().await;
    f.deliver(1).await;
    f.commands(&[("move", click())]);
    settle().await;
    assert_eq!(f.count("act"), 1);
    let point = Event::Pointer {
        to: [1., 2.],
        ms: 175,
    };
    f.post(Signal::Cursor(Event::Borrowed(true)));
    f.post(Signal::Cursor(point.clone()));
    settle().await;
    assert!(f.event(Event::Borrowed(true)) && f.event(point));
    assert!(f.results().is_empty());
    f.landed("move");
    f.post(Signal::Text(
        r#"{"type":"computer.label.updated","text":""}"#.into(),
    ));
    settle().await;
    assert_eq!(f.count("release"), 1);
    f.post(Signal::Closed);
    settle().await;
    assert!(!f.event(Event::Borrowed(false)));
    assert!(f.event(Event::Phase(Phase::Off)));
    assert_eq!(f.count("release"), 2);
}

#[tokio::test(start_paused = true)]
async fn untitled_task_releases_inputs_after_ten_seconds() {
    let (f, _tx, _) = setup().await;
    f.ready().await;
    f.commands(&[("a", press())]);
    settle().await;
    f.landed("a");
    settle().await;
    advance(9990).await;
    assert_eq!(f.count("release"), 0);
    advance(50).await;
    assert_eq!(f.count("release"), 1);
    assert_eq!(f.count("close"), 0);
}

#[tokio::test(start_paused = true)]
async fn show_account_errors_even_after_ready() {
    for (code, trouble) in [
        ("invalid_session", Trouble::SignInExpired),
        ("rate_limit_exceeded", Trouble::AllowanceUsedUp),
    ] {
        let (f, _tx, _) = setup().await;
        f.ready().await;
        f.post(Signal::Text(
            json!({"type":"error","error":{"code":code}}).to_string(),
        ));
        settle().await;
        assert!(f.event(Event::Trouble(trouble)));
        assert_eq!(f.count("close"), 0);
    }
}

#[tokio::test(start_paused = true)]
async fn a_disconnect_preserves_the_limit_notice_unless_work_resumed() {
    for (end, resumed) in [
        (Signal::Closed, false),
        (
            Signal::Text(json!({"type":"session.closed","reason":"server_error"}).to_string()),
            false,
        ),
        (Signal::Closed, true),
    ] {
        let (f, _tx, _) = setup().await;
        f.ready().await;
        f.post(Signal::Text(
            json!({"type":"error","error":{"code":"rate_limit_exceeded"}}).to_string(),
        ));
        if resumed {
            f.commands(&[("a", press())]);
        }
        f.post(end);
        settle().await;
        assert!(f.event(Event::Trouble(Trouble::AllowanceUsedUp)));
        assert_eq!(f.event(Event::Trouble(Trouble::Lost)), resumed);
        assert_eq!(f.count("close"), 1);
    }
}

fn wait() -> Value {
    json!({"type":"computer.wait","ms":50})
}

/// The real service sends short waits all the time while it only listens.
#[tokio::test(start_paused = true)]
async fn waiting_is_not_work_and_ignores_the_mouse() {
    let (f, _tx, _) = setup().await;
    f.ready().await;
    for i in 0..30 {
        if i % 3 == 0 {
            f.post(Signal::Motion);
        }
        f.commands(&[(&format!("w{i}"), wait())]);
        settle().await;
        advance(100).await;
        settle().await;
    }
    assert!(!f.event(Event::Phase(Phase::Working)));
    assert!(!f.event(Event::Yielding(true)));
    assert_eq!(f.results().len(), 30);
    assert!(f.results().iter().all(|(_, done)| *done));
}

#[tokio::test(start_paused = true)]
async fn an_answer_appears_while_the_person_uses_the_computer() {
    let (f, _tx, _) = setup().await;
    f.ready().await;
    f.commands(&[("press", press())]);
    settle().await;
    f.landed("press");
    f.post(Signal::Motion);
    settle().await;
    f.commands(&[
        ("later", press()),
        (
            "answer",
            json!({"type":"computer.ink","tool":"text1","text":"Tuesday","points":["5,5"]}),
        ),
    ]);
    settle().await;
    assert!(f.event(Event::Yielding(true)));
    f.post(Signal::PersonInput);
    settle().await;
    advance(200).await;
    settle().await;
    let results = f.results();
    assert!(results.contains(&("later".into(), false)));
    assert!(results.contains(&("answer".into(), true)));
}

#[tokio::test(start_paused = true)]
async fn escape_stays_available_after_an_answer_and_during_long_actions() {
    let (f, tx, _) = setup().await;
    f.ready().await;
    f.commands(&[
        (
            "note",
            json!({"type":"computer.ink","tool":"text1","text":"ok","points":["5,5"]}),
        ),
        ("a", press()),
    ]);
    advance(11000).await;
    let phase = || {
        f.0.lock()
            .unwrap()
            .events
            .iter()
            .rev()
            .find_map(|e| match e {
                Event::Phase(p) => Some(*p),
                _ => None,
            })
    };
    assert_eq!(phase(), Some(Phase::Working));
    f.landed("a");
    f.commands(&[("q", ask()), ("b", press())]);
    settle().await;
    f.0.lock().unwrap().events.clear();
    tx.send(Intent::Answer {
        id: "q".into(),
        yes: true,
    })
    .unwrap();
    settle().await;
    assert_eq!(phase(), Some(Phase::Working));
}
#[tokio::test(start_paused = true)]
async fn mute_ends_with_the_session() {
    let (f, tx, _) = setup().await;
    f.ready().await;
    for intent in [Intent::Mute(true), Intent::Stop, Intent::Start] {
        tx.send(intent).unwrap();
    }
    settle().await;
    f.ready().await;
    f.microphone_block();
    settle().await;
    assert_eq!(f.count("voice"), 1);
}

#[tokio::test(start_paused = true)]
async fn only_new_unmuted_speech_resumes_after_halt() {
    let (f, tx, _) = setup().await;
    f.ready().await;
    tx.send(Intent::Halt).unwrap();
    f.post(Signal::SpeechStarted);
    settle().await;
    f.commands(&[("late", press())]);
    settle().await;
    assert_eq!(f.count("act"), 0);
    tx.send(Intent::Mute(true)).unwrap();
    f.post(Signal::SpeechStarted);
    f.commands(&[("muted", press())]);
    settle().await;
    assert_eq!(f.count("act"), 0);
    tx.send(Intent::Mute(false)).unwrap();
    f.post(Signal::SpeechStarted);
    f.commands(&[("new", press())]);
    settle().await;
    assert_eq!(f.count("act"), 1);
}

#[tokio::test(start_paused = true)]
async fn withdrawal_drops_only_work_before_it_even_in_the_same_message() {
    for same in [true, false] {
        let (f, tx, _) = setup().await;
        f.ready().await;
        f.commands(&[("q", ask()), ("old", press())]);
        settle().await;
        let cancel = (
            "cancel",
            json!({"type":"computer.confirm.cancel","target_command_id":"q"}),
        );
        if same {
            f.commands(&[cancel, ("new", press())]);
        } else {
            f.commands(&[cancel]);
            f.commands(&[("new", press())]);
        }
        tx.send(Intent::Answer {
            id: "q".into(),
            yes: true,
        })
        .unwrap();
        settle().await;
        f.landed("new");
        settle().await;
        assert_eq!(
            f.results(),
            [
                ("q".into(), false),
                ("old".into(), false),
                ("cancel".into(), true),
                ("new".into(), true)
            ]
        );
        assert_eq!(f.count("act"), 1);
    }
}

#[tokio::test(start_paused = true)]
async fn no_blocks_delayed_input_until_another_request() {
    let (f, tx, _) = setup().await;
    f.ready().await;
    f.commands(&[("q", ask())]);
    settle().await;
    tx.send(Intent::Answer {
        id: "q".into(),
        yes: false,
    })
    .unwrap();
    advance(50).await;
    f.commands(&[("late", press())]);
    settle().await;
    assert_eq!(f.count("act"), 0);
}

#[tokio::test(start_paused = true)]
async fn a_still_screen_repeats_on_every_capture_but_never_across_layouts() {
    let (f, _tx, _) = setup().await;
    f.ready().await;
    f.deliver(1).await;
    for serial in 2..=11 {
        advance(100).await;
        f.post(Signal::Unchanged);
        settle().await;
        assert_eq!(f.0.lock().unwrap().frames.last(), Some(&serial));
        f.post(Signal::Delivered {
            serial,
            success: true,
        });
        settle().await;
    }
    f.post(Signal::Layout(layout(2)));
    f.post(Signal::Unchanged);
    settle().await;
    assert_eq!(f.0.lock().unwrap().frames.len(), 11);
}

#[tokio::test(start_paused = true)]
async fn the_click_that_says_yes_does_not_cancel_what_it_allows() {
    for clicks_again in [false, true] {
        let (f, tx, _) = setup().await;
        f.ready().await;
        f.commands(&[("ask", ask()), ("go", press())]);
        settle().await;
        let person = |now| f.0.lock().unwrap().person = (now, now);
        person(Some(Instant::now()));
        advance(5).await;
        tx.send(Intent::Answer {
            id: "ask".into(),
            yes: true,
        })
        .unwrap();
        settle().await;
        advance(100).await;
        // It waits for the mouse to rest. Another click in that time does take over.
        assert_eq!(f.count("act"), 0);
        if clicks_again {
            person(Some(Instant::now()));
        }
        for _ in 0..40 {
            advance(100).await;
        }
        assert_eq!(f.count("act"), usize::from(!clicks_again));
    }
}

/// Live, a changed setting reconnected between the person's yes and the step it was for.
#[tokio::test(start_paused = true)]
async fn a_new_connection_waits_for_the_step_after_a_yes_and_for_the_person() {
    let (f, tx, _) = setup().await;
    f.ready().await;
    f.commands(&[("q", ask())]);
    settle().await;
    tx.send(Intent::Apply(Box::new(Options {
        planner: true,
        ..Options::default()
    })))
    .unwrap();
    settle().await;
    f.commands(&[("c", json!({"type":"computer.confirm.cancel"}))]);
    advance(600).await;
    assert_eq!(f.count("open"), 1);
    f.commands(&[("step", press())]);
    settle().await;
    assert_eq!(f.count("act"), 1);
    f.landed("step");
    advance(9000).await;
    f.post(Signal::Talking(true));
    settle().await;
    assert_eq!(f.count("open"), 1);
    advance(3000).await;
    assert_eq!(f.count("open"), 1);
    f.post(Signal::Talking(false));
    settle().await;
    advance(4000).await;
    assert_eq!(f.count("open"), 1);
    advance(1500).await;
    assert_eq!(f.count("open"), 2);
}

#[tokio::test(start_paused = true)]
async fn wait_for_outputs_to_settle_and_retry_only_once() {
    let (f, tx, _notices) = setup().await;
    let old = f.inbox();
    f.post(Signal::Trouble(Trouble::ScreenChanged));
    settle().await;
    assert!(old.stop.is_cancelled());
    advance(700).await;
    tx.send(Intent::Screens(Box::default())).unwrap();
    settle().await;
    advance(700).await;
    assert_eq!(f.count("open"), 1);
    advance(500).await;
    assert_eq!(f.count("open"), 2);
    f.post(Signal::Trouble(Trouble::ScreenChanged));
    settle().await;
    advance(2000).await;
    assert_eq!(f.count("open"), 2);
    assert!(f.event(Event::Trouble(Trouble::ScreenChanged)));
}

#[tokio::test(start_paused = true)]
async fn an_unplugged_screen_ends_the_session_for_good() {
    let (f, tx, _notices) = setup().await;
    let old = f.inbox();
    f.post(Signal::Trouble(Trouble::Unplugged));
    settle().await;
    assert!(old.stop.is_cancelled());
    assert!(f.event(Event::Trouble(Trouble::Unplugged)));
    // The app hears about the screens a moment later, and again when one returns.
    for _ in 0..2 {
        tx.send(Intent::Screens(Box::default())).unwrap();
        advance(3000).await;
    }
    assert_eq!(f.count("open"), 1);
}

#[tokio::test(start_paused = true)]
async fn a_new_connection_keeps_the_screen_that_was_picked() {
    let (f, tx, _notices) = setup().await;
    tx.send(Intent::Stop).unwrap();
    settle().await;
    {
        let mut trace = f.0.lock().unwrap();
        trace.waits = true;
        trace.shares.clear();
    }
    tx.send(Intent::Start).unwrap();
    settle().await;
    let left_appears = || {
        let mut left = layout(1);
        left.screen.id = "left".into();
        f.post(Signal::Layout(left))
    };
    let shares = || f.0.lock().unwrap().shares.clone();
    let left = Share::One("left".into());
    let right = Share::One("right".into());
    let apply = |thinking, share: &Share| {
        let share = share.clone();
        let options = Options {
            thinking,
            share,
            ..Options::default()
        };
        tx.send(Intent::Apply(Box::new(options))).unwrap()
    };
    // Changed before the screen was known, and again after.
    for thinking in [Thinking::Medium, Thinking::High] {
        apply(thinking, &Share::Primary);
        settle().await;
        left_appears();
        f.ready().await;
        advance(200).await;
    }
    assert_eq!(shares(), [Share::Primary, Share::Primary, left.clone()]);
    // The desktop made us look again.
    left_appears();
    f.ready().await;
    f.post(Signal::Trouble(Trouble::ScreenChanged));
    settle().await;
    advance(700).await;
    advance(500).await;
    assert_eq!(shares()[3..], [left]);
    // Off and on again picks anew.
    tx.send(Intent::Stop).unwrap();
    settle().await;
    tx.send(Intent::Start).unwrap();
    settle().await;
    assert_eq!(shares()[4..], [Share::Primary]);
    // The person's own choice always counts.
    left_appears();
    f.ready().await;
    apply(Thinking::High, &right);
    settle().await;
    advance(200).await;
    assert_eq!(shares()[5..], [right]);
}

#[tokio::test(start_paused = true)]
async fn stop_cancels_the_screen_retry() {
    let (f, tx, _notices) = setup().await;
    f.post(Signal::Trouble(Trouble::ScreenChanged));
    settle().await;
    tx.send(Intent::Stop).unwrap();
    settle().await;
    advance(1500).await;
    assert_eq!(f.count("open"), 1);
    assert!(f.event(Event::Phase(Phase::Off)));
}
