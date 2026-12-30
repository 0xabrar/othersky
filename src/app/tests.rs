//! What needs a device to read, a file or a clock on a real desktop. The rest is in the tests of the
//! controller, which go through pretend windows too.
use super::*;
use Input as I;
use othersky_core::{Abilities, Desktop, Phase, Plan};

struct Run {
    app: App,
    now: Instant,
}
impl Run {
    fn new(desktop: Desktop) -> Self {
        let now = Instant::now();
        let screens = vec![Screen {
            id: "one".into(),
            area: [0., 0., 1920., 1080.],
        }];
        let quirks = Quirks::of(desktop);
        let app = App::new(quirks, Settings::default(), screens, false, now);
        Self { app, now }
    }
    fn on(desktop: Desktop) -> Self {
        let mut s = Self::new(desktop);
        s.give(I::Toggle);
        s.event(Event::Abilities(Abilities {
            input: true,
            sees_person: true,
            tab_confirm: desktop == Desktop::X11,
            knows_windows: true,
        }));
        s.event(Event::Phase(Phase::Listening));
        s
    }
    fn give(&mut self, input: Input) -> Vec<Do> {
        self.app.handle(input, self.now)
    }
    fn event(&mut self, event: Event) -> Vec<Do> {
        self.give(I::Event(event))
    }
    fn wait(&mut self, time: u64) -> Vec<Do> {
        self.now += ms(time);
        self.give(I::Time)
    }
    fn ask(&mut self) {
        self.event(Event::Ask(Question {
            id: "a".into(),
            title: "Pay?".into(),
            detail: String::new(),
            about: None,
        }));
        self.give(I::Shown("a".into(), [0., 0., 200., 38.]));
        self.wait(900);
    }
    /// A click that arrives now, on something Skydive pressed `skydive` ago and with the person's
    /// last press `person` ago.
    fn click(&self, skydive: Option<u64>, person: Option<u64>) -> Option<Click> {
        let ago = |time: Option<u64>| time.map(|t| self.now - ms(t));
        Some(Click {
            skydive: ago(skydive),
            person: Some(ago(person)),
        })
    }
}
fn told(todo: &[Do]) -> Vec<&Intent> {
    let intents = todo.iter().filter_map(|what| match what {
        Do::Tell(Intent::Apply(_) | Intent::Refresh) => None,
        Do::Tell(intent) => Some(intent),
        _ => None,
    });
    intents.collect()
}
fn notice(todo: &[Do]) -> Option<&str> {
    todo.iter().find_map(|what| match what {
        Do::Notice { message, .. } => Some(message.as_str()),
        _ => None,
    })
}

#[test]
fn retry_checks_the_saved_login_without_opening_the_browser() {
    let mut s = Run::new(Desktop::X11);
    s.event(Event::Account(Account::Unavailable));
    let actions = s.give(I::Refresh);
    assert!(
        actions
            .iter()
            .any(|a| matches!(a, Do::Account(Account::Checking)))
    );
    assert!(
        actions
            .iter()
            .any(|a| matches!(a, Do::Tell(Intent::Refresh)))
    );
    assert!(told(&actions).is_empty());
    s.event(Event::Account(Account::SignedIn("Signed in".into())));
    assert!(told(&s.give(I::Refresh)).is_empty());
}

#[test]
fn the_device_says_who_clicked_stop() {
    let mut s = Run::on(Desktop::Gnome);
    s.now += ms(60_000);
    for (skydive, person, stops) in [
        (Some(50), None, false),
        (Some(1500), Some(9000), false),
        // The person clicked there as well, or Skydive pressed somewhere else.
        (Some(50), Some(40), true),
        (Some(500), Some(900), true),
        (None, Some(40), true),
    ] {
        let click = s.click(skydive, person);
        let todo = s.give(I::Power(click));
        assert_eq!(
            told(&todo) == [&Intent::Stop],
            stops,
            "{skydive:?} {person:?}"
        );
        if stops {
            s.give(I::Toggle);
        }
    }
}

#[test]
fn only_a_press_on_the_device_says_yes_or_unmutes() {
    let mut s = Run::on(Desktop::Sway);
    s.ask();
    let confirm = |s: &Run, press: Option<u64>| I::Confirm {
        id: "a".into(),
        down: s.now,
        press: Some(press.map(|t| s.now - ms(t))),
        up: true,
    };
    for press in [None, Some(5000), Some(600)] {
        assert_eq!(s.give(confirm(&s, press)), []);
    }
    let todo = s.give(confirm(&s, Some(20)));
    assert!(matches!(&todo[..], [.., Do::Answer { yes: true, .. }]));

    let mute = |s: &Run, press: Option<u64>| I::Mute {
        press: Some(press.map(|t| s.now - ms(t))),
    };
    assert_eq!(told(&s.give(mute(&s, None))), [&Intent::Mute(true)]);
    for press in [None, Some(3000)] {
        assert_eq!(told(&s.give(mute(&s, press))), [] as [&Intent; 0]);
    }
    assert_eq!(told(&s.give(mute(&s, Some(20)))), [&Intent::Mute(false)]);
    // Only X11 can tell whose shortcut it was.
    s.give(I::ToggleMute { person: false });
    let todo = s.give(I::ToggleMute { person: false });
    assert_eq!(told(&todo), [] as [&Intent; 0]);
}

#[test]
fn add_and_open_file_are_only_for_the_person() {
    let mut s = Run::on(Desktop::Sway);
    s.now += ms(60_000);
    let add = |click| I::Add {
        what: Add::Shortcuts,
        click,
    };
    let open = |click| I::OpenConfig("/config".into(), click);
    let skydive = s.click(Some(20), None);
    let person = s.click(None, Some(20));
    assert!(!s.give(add(skydive)).contains(&Do::Add(Add::Shortcuts)));
    assert_eq!(s.give(open(skydive)), []);
    assert_eq!(s.give(add(person)), [Do::Add(Add::Shortcuts)]);
    assert_eq!(s.give(open(person)), [Do::OpenConfig("/config".into())]);
    // Nothing says whose key it was, so while it is on a key doesn't count.
    assert!(!s.give(add(None)).contains(&Do::Add(Add::Shortcuts)));
    s.give(I::Toggle);
    assert_eq!(s.give(add(None)), [Do::Add(Add::Shortcuts)]);
}

#[test]
fn what_was_on_its_way_when_it_stopped_does_nothing() {
    let mut s = Run::on(Desktop::X11);
    s.give(I::Toggle);
    for event in [
        Event::Phase(Phase::Working),
        Event::Task("Drawing".into()),
        Event::Busy(true),
        Event::Draw(Draw::Clear),
        Event::PointerAt([5., 5.]),
        Event::Ask(Question {
            id: "a".into(),
            title: "Pay?".into(),
            detail: String::new(),
            about: None,
        }),
    ] {
        assert_eq!(s.event(event), []);
    }
    assert!(!s.app.on());
    // Turned on again at once, the engine still has the old end to report first.
    s.give(I::Toggle);
    s.event(Event::Phase(Phase::Off));
    s.event(Event::Phase(Phase::Connecting));
    s.event(Event::Phase(Phase::Listening));
    assert!(s.app.on());
}

#[test]
fn a_new_connection_keeps_what_was_typed_and_drops_the_question() {
    let mut s = Run::on(Desktop::Kde);
    s.ask();
    let todo = s.event(Event::Phase(Phase::Connecting));
    assert!(!todo.iter().any(|d| matches!(d, Do::Answer { .. })));
    assert!(!s.app.asking());
    let text = String::from("draw a cat");
    s.give(I::Say {
        text: text.clone(),
        up: false,
    });
    s.event(Event::Phase(Phase::Connecting));
    let todo = s.event(Event::Phase(Phase::Listening));
    assert_eq!(told(&todo), [&Intent::Say(text)]);
}

#[test]
fn a_view_only_session_says_so_once() {
    let mut s = Run::new(Desktop::Gnome);
    s.give(I::Toggle);
    s.event(Event::Abilities(Abilities::default()));
    let todo = s.event(Event::Phase(Phase::Listening));
    let what = "Skydive can see your screen but can’t click or type.";
    assert_eq!(notice(&todo), Some(what));
    s.event(Event::Phase(Phase::Working));
    let todo = s.event(Event::Phase(Phase::Listening));
    assert_eq!(notice(&todo), None);
}

#[test]
fn a_plan_asks_until_it_gets_an_answer() {
    let mut s = Run::on(Desktop::X11);
    s.event(Event::Plan(Plan {
        goal: "A free day".into(),
        step: String::new(),
        question: Some("Which day?".into()),
    }));
    let (look, _) = s.app.look();
    assert_eq!(
        (look.mood, look.task.as_str()),
        (Mood::YourTurn, "A free day")
    );
    let todo = s.give(I::Type);
    assert!(matches!(
        &todo[..],
        [
            ..,
            Do::Open {
                answering: true,
                ..
            }
        ]
    ));
    s.give(I::Say {
        text: "Friday".into(),
        up: false,
    });
    assert_ne!(s.app.look().0.mood, Mood::YourTurn);
}

#[test]
fn skydive_can_report_an_exhausted_allowance() {
    let mut s = Run::new(Desktop::X11);
    let todo = s.event(Event::Trouble(Trouble::AllowanceUsedUp));
    let used = "Allowance used up.";
    assert_eq!(notice(&todo), Some(used));
}

#[test]
fn picking_another_screen_starts_again_only_while_it_is_on() {
    let mut s = Run::on(Desktop::Gnome);
    let todo = s.give(I::AskAgain);
    assert_eq!(told(&todo), [&Intent::Stop, &Intent::Start]);
    s.give(I::Toggle);
    assert_eq!(s.give(I::AskAgain), []);
}
