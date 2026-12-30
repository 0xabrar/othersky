//! What a person would notice, with windows that exist only in memory and a clock we move by hand.
use super::*;
use crate::curtain::Curtain;
use crate::{
    answers,
    answers_windows::Ink,
    limits::Privacy,
    notice::Notice,
    outputs,
    panel::{self, Panel},
    place, question,
    sky::Sky,
};
use othersky_away::Away;
use othersky_core::{
    Abilities, Desktop as Name, Event, Layout, Limits, OffLimits, Phase, Question, Share, Trouble,
};
use othersky_desktops::{Quirks, Sees};
use rune::{AppHandle, Availability, OverlayHandle, Tx};
use std::sync::{Mutex, MutexGuard, atomic::Ordering, mpsc};

/// The places of the screens are the same for the whole program, so there is one stage at a time.
static SCREENS: Mutex<()> = Mutex::new(());
const ONE: &[(&str, f32)] = &[("one", 0.)];
const TWO: &[(&str, f32)] = &[("one", 0.), ("two", 1920.)];
const EVERY: [Name; 7] = [
    Name::X11,
    Name::Gnome,
    Name::Kde,
    Name::Sway,
    Name::Hyprland,
    Name::Niri,
    Name::Other,
];

/// A window that is only its state.
struct Window<T: 'static> {
    handle: OverlayHandle<T>,
    state: T,
    up: bool,
}
impl<T> Window<T> {
    fn new(handle: OverlayHandle<T>, state: T) -> Self {
        Self {
            handle,
            state,
            up: false,
        }
    }
    /// Does what was asked of the window. True when there was something.
    fn settle(&mut self) -> bool {
        let shared = &self.handle.shared;
        let mut tx = Tx::default();
        let updates = shared.updates.lock().unwrap().take();
        let mut any = !updates.is_empty();
        for update in updates {
            update(&mut self.state, &mut tx);
        }
        let presented = shared.after_presented.lock().unwrap().take();
        any |= !presented.is_empty();
        for then in presented {
            let outcome = rune::PresentedOutcome::Presented(None);
            then(&mut self.state, outcome, &mut tx);
        }
        if let Some(change) = shared.core.requests.lock().unwrap().visibility.take() {
            self.up = format!("{change:?}").starts_with("Show");
            any = true;
        }
        any
    }
}

struct Stage {
    m: Controller,
    now: Instant,
    bus: Receiver<Msg>,
    orders: Receiver<Intent>,
    /// The options that went to the engine, in the order they went.
    applied: Vec<othersky_core::Options>,
    privacy: Privacy,
    sky: Window<Sky>,
    panel: Window<Panel>,
    notice: Window<Notice>,
    note: Window<question::Prompt>,
    _dir: tempfile::TempDir,
    _screens: MutexGuard<'static, ()>,
}
impl Stage {
    fn new(name: Name) -> Self {
        Self::with(name, ONE, Settings::default())
    }
    fn with(name: Name, screens: &[(&str, f32)], prefs: Settings) -> Self {
        let guard = SCREENS.lock().unwrap_or_else(|e| e.into_inner());
        outputs::pretend(screens);
        let quirks = Quirks::of(name);
        let privacy = Privacy::default();
        let (bus, rx) = mpsc::channel();
        let (engine, orders) = mpsc::channel();
        let dir = tempfile::tempdir().unwrap();
        let mut sky = Window::new(OverlayHandle::pending().1, Sky::new(bus.clone(), quirks));
        let mut panel = Window::new(
            OverlayHandle::pending().1,
            Panel::new(bus.clone(), prefs.clone(), false, privacy.clone(), quirks),
        );
        let input = Some(panel::Entry::new(bus.clone()));
        if quirks.field.in_sky() {
            sky.state.input = input
        } else {
            panel.state.input = input
        }
        let notice = Window::new(OverlayHandle::pending().1, Notice::new(bus.clone()));
        let note = Window::new(
            OverlayHandle::pending().1,
            question::Prompt::new(bus.clone()),
        );
        let ui = Ui {
            quirks,
            app: AppHandle {
                shared: Default::default(),
            },
            sky: sky.handle.clone(),
            drag_image: None,
            panel: panel.handle.clone(),
            notice: notice.handle.clone(),
            note: note.handle.clone(),
            privacy: privacy.clone(),
            ink: Ink::pretend(
                answers::Sheet::new(bus, answers::desktop(1920, 1080), 20),
                quirks,
            ),
            pointer: None,
        };
        let mut m = Controller::new(
            ui,
            Keys::pretend(),
            prefs,
            Engine::Demo(engine, None),
            dir.path().into(),
        )
        .unwrap();
        m.read_devices = || None;
        m.say_outside = |_| {};
        let mut stage = Self {
            m,
            now: Instant::now(),
            bus: rx,
            orders,
            applied: vec![],
            privacy,
            sky,
            panel,
            notice,
            note,
            _dir: dir,
            _screens: guard,
        };
        stage.window(Availability::Available);
        stage.sky(Availability::Available);
        stage.settle();
        stage.told();
        stage
    }
    /// What the desktop says about the question's window.
    fn window(&self, is: Availability) {
        let core = &self.note.handle.shared.core;
        core.availability.store(code(is), Ordering::Release)
    }
    /// The same about the sky. When it is not there, the graphics driver can't draw it.
    fn sky(&self, is: Availability) {
        let core = &self.sky.handle.shared.core;
        *core.failure.lock().unwrap() =
            (is == Availability::Unavailable).then(|| "no device".into());
        core.availability.store(code(is), Ordering::Release)
    }
    fn send(&mut self, msg: Msg) {
        self.m.handle(msg, self.now).unwrap();
        self.settle()
    }
    fn event(&mut self, event: Event) {
        self.send(Msg::Event(event))
    }
    fn settle(&mut self) {
        loop {
            self.m.tick(self.now).unwrap();
            self.m.show();
            let any = [
                self.sky.settle(),
                self.panel.settle(),
                self.notice.settle(),
                self.note.settle(),
            ];
            if !any.contains(&true) {
                break;
            }
        }
        while let Ok(msg) = self.bus.try_recv() {
            self.send(msg)
        }
    }
    fn wait(&mut self, ms: u64) {
        let end = self.now + Duration::from_millis(ms);
        while self.now < end {
            self.now = end.min(self.now + Duration::from_millis(100));
            self.settle()
        }
    }
    /// What the engine was told since the last time, without the options.
    fn told(&mut self) -> Vec<Intent> {
        let mut told = vec![];
        for order in self.orders.try_iter() {
            match order {
                Intent::Apply(options) => self.applied.push(*options),
                Intent::Refresh | Intent::Typing(_) => {}
                Intent::Screens(options) => {
                    self.applied.push((*options).clone());
                    told.push(Intent::Screens(options))
                }
                order => told.push(order),
            }
        }
        told
    }
    fn mood(&self) -> crate::state::Mood {
        self.sky.state.mood
    }
    fn notice(&self) -> Option<&str> {
        let n = &self.notice;
        assert!(n.up || n.state.shut);
        (!n.state.shut).then_some(n.state.message.as_str())
    }
    fn settings(&self) -> bool {
        self.sky.state.settings
    }
    fn typing(&self) -> bool {
        self.sky.state.typing
    }
    fn asking(&self) -> bool {
        self.note.up && self.privacy.private_keys()
    }

    fn quirks(&self) -> &'static Quirks {
        self.sky.state.quirks
    }
    /// The person clicks the sky, or stop.
    fn power(&mut self) {
        if self.quirks().sees == Sees::Everything {
            self.send(Msg::Click(true))
        }
        let at = [place::WINDOW[0] / 2., place::WINDOW[1] / 2.];
        self.send(Msg::Power(Some(at)))
    }
    /// Skydive clicks in the middle of the sky's window.
    fn skydive_clicks(&mut self, msg: fn(At) -> Msg) {
        self.privacy.pressing(self.privacy.sky().unwrap());
        if self.quirks().sees == Sees::Everything {
            self.send(Msg::Click(false))
        }
        let at = [place::WINDOW[0] / 2., place::WINDOW[1] / 2.];
        self.send(msg(Some(at)))
    }
    fn connect(&mut self) {
        self.power();
        assert_eq!(self.told(), [Intent::Start]);
        self.event(Event::Phase(Phase::Connecting));
        self.connected()
    }
    fn connected(&mut self) {
        let sees = self.quirks().sees == Sees::Everything;
        self.event(Event::Layout(layout("one")));
        self.event(Event::Abilities(Abilities {
            input: true,
            tab_confirm: sees,
            sees_person: sees,
            knows_windows: true,
        }));
        self.event(Event::Phase(Phase::Listening));
    }
    fn ready(name: Name) -> Self {
        let mut s = Self::new(name);
        s.connect();
        s
    }
    fn ask(&mut self, id: &str) {
        self.event(Event::Ask(Question {
            id: id.into(),
            title: "Send this email?".into(),
            detail: String::new(),
            about: None,
        }));
        self.send(Msg::Shown(id.into(), [800., 100., 200., 38.]))
    }
    /// The person clicks the question.
    fn confirm(&mut self, id: &str) {
        if self.quirks().sees == Sees::Everything {
            self.send(Msg::Click(true))
        }
        self.send(Msg::Confirm(id.into(), self.now))
    }
    fn working(&mut self) {
        self.event(Event::Phase(Phase::Working));
        self.event(Event::Busy(true));
        self.event(Event::Task("Drawing a cat".into()));
    }
    fn plug(&mut self, screens: &[(&str, f32)]) {
        outputs::pretend(screens);
        self.send(Msg::Screens)
    }
}
fn code(is: Availability) -> u8 {
    match is {
        Availability::Unknown => 0,
        Availability::Available => 1,
        Availability::Unavailable => 2,
    }
}
fn layout(id: &str) -> Layout {
    let mut layout = answers::desktop(1920, 1080);
    layout.screen.id = id.into();
    layout
}
fn answer(id: &str, yes: bool) -> Intent {
    Intent::Answer { id: id.into(), yes }
}
use crate::state::Mood;

#[test]
fn a_click_turns_it_on_and_another_turns_it_off_at_once() {
    for name in EVERY {
        let mut s = Stage::new(name);
        assert_eq!(s.mood(), Mood::Off);
        assert!(s.sky.up);
        s.connect();
        assert_eq!(s.mood(), Mood::Listening);
        s.working();
        assert_eq!(s.mood(), Mood::Working);
        assert_eq!(s.sky.state.task, "Drawing a cat");
        s.power();
        assert_eq!(s.told(), [Intent::Stop]);
        assert_eq!((s.mood(), s.sky.state.task.as_str()), (Mood::Off, ""));
        // The engine says so too, later.
        s.event(Event::Phase(Phase::Off));
        assert_eq!((s.mood(), s.told()), (Mood::Off, vec![]));
    }
}

#[test]
fn stop_always_stops() {
    type Before = fn(&mut Stage);
    let states: [Before; 9] = [
        |s| {
            s.power();
            s.told();
        },
        |_| {},
        Stage::working,
        |s| s.event(Event::Phase(Phase::Checking)),
        |s| s.ask("a"),
        |s| s.send(Msg::Type),
        |s| s.send(Msg::Panel),
        |s| {
            s.send(Msg::Panel);
            s.send(Msg::Record(false));
        },
        |s| s.send(Msg::Mute),
    ];
    for name in EVERY {
        for (i, before) in states.into_iter().enumerate() {
            let mut s = if i == 0 {
                Stage::new(name)
            } else {
                Stage::ready(name)
            };
            before(&mut s);
            s.told();
            s.power();
            assert_eq!(s.told(), [Intent::Stop], "{name:?} {i}");
            assert_eq!(s.mood(), Mood::Off);
            assert!(!s.settings() && !s.typing() && !s.sky.state.muted);
            assert!(!s.privacy.private_keys(), "{name:?} {i}");
            s.wait(70_000);
            assert_eq!(s.told(), [], "{name:?} {i}: nothing comes after it");
            assert_eq!(s.notice(), None);
        }
    }
}

#[test]
fn skydive_cannot_turn_it_off_and_the_person_can() {
    for name in EVERY {
        let mut s = Stage::ready(name);
        s.working();
        s.skydive_clicks(Msg::Power);
        s.skydive_clicks(Msg::Quit);
        assert_eq!(s.told(), [], "{name:?}");
        assert_eq!(s.mood(), Mood::Working);
        // In the same place only time tells the two apart, where no device can be read.
        s.power();
        assert_eq!(s.told(), [], "{name:?}");
        s.wait(1000);
        s.power();
        assert_eq!(s.told(), [Intent::Stop], "{name:?}");
        // The only thing to do with an off sky is to turn it on.
        s.skydive_clicks(Msg::Power);
        assert_eq!(s.told(), [Intent::Start]);
    }
}

#[test]
fn only_the_person_unmutes() {
    let mut s = Stage::ready(Name::X11);
    s.send(Msg::Mute);
    assert_eq!(s.told(), [Intent::Mute(true)]);
    assert_eq!(s.mood(), Mood::Muted);
    s.send(Msg::Mute);
    s.send(Msg::Click(false));
    s.send(Msg::Mute);
    assert_eq!((s.mood(), s.told()), (Mood::Muted, vec![]));
    s.send(Msg::Click(true));
    s.wait(2100);
    s.send(Msg::Mute);
    assert_eq!(s.told(), [], "that click was for something else");
    s.send(Msg::Click(true));
    s.send(Msg::Mute);
    assert_eq!(s.told(), [Intent::Mute(false)]);
    assert_eq!(s.mood(), Mood::Listening);
    s.send(Msg::ToggleMute);
    s.send(Msg::ToggleMute);
    assert_eq!(s.told(), [Intent::Mute(true), Intent::Mute(false)]);
}

#[test]
fn where_no_device_can_be_read_a_click_unmutes_unless_skydive_works() {
    for name in EVERY.into_iter().filter(|n| *n != Name::X11) {
        let mut s = Stage::ready(name);
        s.send(Msg::Mute);
        s.event(Event::Busy(true));
        s.send(Msg::Mute);
        assert_eq!(s.told(), [Intent::Mute(true)]);
        s.event(Event::Busy(false));
        s.send(Msg::Mute);
        assert_eq!(s.told(), [Intent::Mute(false)]);
    }
}

#[test]
fn the_persons_click_says_yes() {
    for name in EVERY {
        let mut s = Stage::ready(name);
        s.ask("a");
        assert_eq!(s.mood(), Mood::YourTurn);
        assert!(s.asking());
        // It was on its way before the question stood still.
        s.confirm("a");
        s.wait(700);
        s.confirm("a");
        assert_eq!(s.told(), [], "{name:?}");
        s.wait(200);
        s.confirm("b");
        assert_eq!(s.told(), []);
        s.confirm("a");
        assert_eq!(s.told(), [answer("a", true)], "{name:?}");
        assert_eq!(s.mood(), Mood::Listening);
        assert!(!s.privacy.private_keys());
        s.confirm("a");
        s.wait(70_000);
        assert_eq!(s.told(), []);
    }
}

#[test]
fn skydives_click_and_a_question_that_moves_say_nothing() {
    let mut s = Stage::ready(Name::X11);
    s.ask("a");
    s.wait(900);
    s.send(Msg::Click(false));
    s.send(Msg::Confirm("a".into(), s.now));
    assert_eq!(s.told(), []);
    s.send(Msg::Shown("a".into(), [900., 100., 200., 38.]));
    s.confirm("a");
    assert_eq!(s.told(), [], "it moved under the pointer");
    s.wait(900);
    s.window(Availability::Unknown);
    s.confirm("a");
    assert_eq!(
        s.told(),
        [answer("a", false)],
        "nobody can say yes to what isn't on the screen"
    );
}

#[test]
fn tab_says_yes_and_escape_says_no_but_not_while_something_is_open() {
    let mut s = Stage::ready(Name::X11);
    s.ask("a");
    s.send(Msg::ChoiceKey(true));
    assert_eq!(s.told(), [], "too soon");
    s.wait(900);
    s.send(Msg::Panel);
    s.send(Msg::ChoiceKey(true));
    s.send(Msg::Close);
    assert_eq!(s.told(), []);
    s.send(Msg::ChoiceKey(true));
    assert_eq!(s.told(), [answer("a", true)]);
    s.ask("b");
    s.wait(900);
    s.send(Msg::ChoiceKey(false));
    assert_eq!(s.told(), [answer("b", false)]);

    drop(s);
    let mut s = Stage::ready(Name::Sway);
    s.ask("a");
    s.wait(900);
    s.send(Msg::ChoiceKey(true));
    assert_eq!(s.told(), [], "nothing says whose key it was");
}

#[test]
fn no_answer_means_no() {
    for name in EVERY {
        let mut s = Stage::ready(name);
        s.ask("a");
        s.wait(59_000);
        assert_eq!(s.told(), []);
        s.wait(1_100);
        assert_eq!(s.told(), [answer("a", false)], "{name:?}");
        assert_eq!(s.notice(), Some("No answer, so it didn’t go ahead."));
        s.ask("b");
        assert_eq!(s.notice(), None, "the question goes where the notice was");
        s.window(Availability::Unavailable);
        s.wait(100);
        assert_eq!(s.told(), [answer("b", false)], "its window is gone");
        assert_eq!(s.notice(), None);
    }
}

#[test]
fn a_question_can_be_taken_back() {
    let mut s = Stage::ready(Name::Kde);
    s.ask("a");
    s.event(Event::AskOver("b".into()));
    assert!(s.asking());
    s.event(Event::AskOver("a".into()));
    assert_eq!(s.mood(), Mood::Listening);
    assert!(!s.asking());
    s.ask("c");
    s.event(Event::Phase(Phase::Working));
    assert_eq!(s.mood(), Mood::YourTurn, "it is still there");
    s.event(Event::Phase(Phase::Connecting));
    assert_eq!((s.mood(), s.asking()), (Mood::Connecting, false));
    assert_eq!(s.told(), []);
}

#[test]
fn typing_during_a_question_says_no_and_something_else() {
    for name in EVERY {
        let mut s = Stage::ready(name);
        s.ask("a");
        s.send(Msg::Type);
        assert!(s.typing());
        s.send(Msg::Say("to Anna instead".into()));
        assert!(!s.typing());
        assert_eq!(
            s.told(),
            [answer("a", false), Intent::Say("to Anna instead".into())]
        );
        s.ask("b");
        s.send(Msg::Say(" Yes ".into()));
        assert_eq!(s.told(), [answer("b", true)]);
    }
}

#[test]
fn what_is_typed_while_connecting_is_kept() {
    for name in EVERY {
        let mut s = Stage::new(name);
        s.power();
        s.send(Msg::Say("draw a cat".into()));
        s.event(Event::Phase(Phase::Connecting));
        s.send(Msg::Say("and a dog".into()));
        assert_eq!(s.told(), [Intent::Start]);
        assert_eq!(s.mood(), Mood::Connecting);
        s.connected();
        let say = |text: &str| Intent::Say(text.into());
        assert_eq!(s.told(), [say("draw a cat"), say("and a dog")]);
        // Not after it was turned off.
        s.power();
        s.power();
        s.send(Msg::Say("a bird".into()));
        s.power();
        s.told();
        s.connect();
        assert_eq!(s.told(), []);
    }
}

#[test]
fn locking_turns_it_off_and_it_stays_off() {
    for away in [Away::Locked as fn(bool) -> Away, Away::Asleep] {
        let mut s = Stage::ready(Name::Gnome);
        s.ask("a");
        s.send(Msg::Away(away(true)));
        assert_eq!((s.told(), s.mood()), (vec![Intent::Stop], Mood::Off));
        assert!(!s.asking());
        s.power();
        s.send(Msg::Toggle);
        s.event(Event::Heard { start: true });
        assert_eq!(s.told(), [], "nothing turns it on behind a lock");
        s.send(Msg::Away(away(false)));
        s.wait(5000);
        assert_eq!((s.told(), s.mood()), (vec![], Mood::Off));
        s.event(Event::Heard { start: true });
        assert_eq!(s.told(), [Intent::Start]);
    }
}

#[test]
fn it_never_works_where_nobody_can_see_the_sky() {
    let mut s = Stage::ready(Name::Sway);
    s.told();
    s.sky(Availability::Unavailable);
    s.wait(100);
    assert_eq!((s.told(), s.mood()), (vec![Intent::Stop], Mood::Off));
    s.wait(2500);
    assert_eq!(s.told(), [Intent::Quit]);
    assert!(s.m.quit);
    drop(s);

    // Turned on before the first frame, it starts with it.
    let mut s = Stage::new(Name::X11);
    s.sky(Availability::Unknown);
    s.power();
    s.wait(500);
    assert!(s.told().is_empty());
    s.sky(Availability::Available);
    s.wait(100);
    assert_eq!(s.told(), [Intent::Start]);
    drop(s);

    // Or never, if there is none. Hiding the sky while it is off makes no difference.
    for show_when_off in [true, false] {
        let prefs = Settings {
            show_when_off,
            ..Settings::default()
        };
        let mut s = Stage::with(Name::X11, ONE, prefs);
        s.sky(Availability::Unknown);
        s.power();
        s.sky(Availability::Unavailable);
        s.wait(2500);
        assert_eq!(s.told(), [Intent::Quit]);
        assert!(s.m.quit);
    }
}

#[test]
fn a_voice_starts_and_stops_it_once() {
    let mut s = Stage::new(Name::X11);
    s.event(Event::Heard { start: false });
    assert_eq!(s.told(), []);
    s.event(Event::Heard { start: true });
    s.event(Event::Heard { start: true });
    assert_eq!(s.told(), [Intent::Start]);
    s.event(Event::Heard { start: false });
    assert_eq!(s.told(), [Intent::Stop]);
}

#[test]
fn escape_twice_drops_the_work_and_says_so_for_two_seconds() {
    let mut s = Stage::ready(Name::X11);
    s.send(Msg::Escape(100));
    s.send(Msg::Escape(200));
    assert_eq!(s.told(), [], "there is nothing to stop");
    s.working();
    s.send(Msg::Escape(1000));
    s.send(Msg::Escape(2000));
    assert_eq!(s.told(), []);
    s.send(Msg::Escape(2400));
    assert_eq!((s.told(), s.mood()), (vec![Intent::Halt], Mood::Stopped));
    s.event(Event::Busy(false));
    s.wait(1900);
    assert_eq!(s.mood(), Mood::Stopped);
    s.wait(200);
    assert_eq!(s.mood(), Mood::Listening);
    // A press before the work began doesn't count.
    s.event(Event::Phase(Phase::Listening));
    s.working();
    s.send(Msg::Escape(5000));
    s.event(Event::Phase(Phase::Listening));
    s.event(Event::Phase(Phase::Working));
    s.send(Msg::Escape(5100));
    assert_eq!(s.told(), []);
}

#[test]
fn escape_twice_drops_a_question_where_one_escape_cannot_answer_it() {
    let mut s = Stage::ready(Name::Niri);
    s.ask("a");
    s.send(Msg::Escape(100));
    s.send(Msg::Escape(300));
    assert_eq!(s.told(), [Intent::Halt]);
    assert_eq!((s.mood(), s.asking()), (Mood::Stopped, false));

    drop(s);
    let mut s = Stage::ready(Name::X11);
    s.ask("a");
    s.send(Msg::Escape(100));
    s.send(Msg::Escape(300));
    assert_eq!((s.told(), s.asking()), (vec![], true));
}

fn chose_the_second() -> Settings {
    Settings {
        screens: vec!["two".into()],
        ..Settings::default()
    }
}

#[test]
fn unplugging_the_shared_screen_turns_it_off_and_says_so() {
    for name in [Name::X11, Name::Kde, Name::Sway, Name::Hyprland] {
        let mut s = Stage::with(name, TWO, chose_the_second());
        s.connect();
        s.event(Event::Layout(layout("two")));
        s.plug(ONE);
        assert_eq!((s.told(), s.mood()), (vec![Intent::Stop], Mood::Off));
        let unplugged = "That screen was unplugged. Click to use this one.";
        assert_eq!(s.notice(), Some(unplugged));
        // It goes on this one.
        s.send(Msg::Help(0));
        assert_eq!((s.told(), s.notice()), (vec![Intent::Start], None));
        assert_eq!(s.applied.last().unwrap().share, Share::Primary);
        // From then on this one is the choice, and the settings say so.
        s.event(Event::Phase(Phase::Connecting));
        s.connected();
        assert_eq!(s.m.app.prefs.screens, ["one"]);
        s.plug(TWO);
        s.told();
        s.send(Msg::Panel);
        assert_eq!(s.panel.state.prefs.screens, ["one"]);
        assert_eq!(s.panel.state.sees.as_deref(), Some("one"));
        s.power();
        s.told();
        assert_eq!(s.applied.last().unwrap().share, Share::One("one".into()));

        drop(s);
        // Or the message goes when the screen comes back, and it stays off.
        let mut s = Stage::with(name, TWO, chose_the_second());
        s.connect();
        s.event(Event::Layout(layout("two")));
        s.plug(ONE);
        s.told();
        s.plug(TWO);
        assert_eq!((s.notice(), s.mood()), (None, Mood::Off));
        s.wait(5000);
        assert!(!s.told().contains(&Intent::Start));
        assert_eq!(s.applied.last().unwrap().share, Share::One("two".into()));
        assert_eq!(s.m.app.prefs.screens, ["two"]);
    }
}

#[test]
fn a_setting_never_brings_back_the_main_screen() {
    for name in [Name::X11, Name::Kde, Name::Sway] {
        // The first session since it was opened, on the screen that was chosen some other day.
        let mut s = Stage::with(name, TWO, chose_the_second());
        s.power();
        s.event(Event::Layout(layout("two")));
        s.event(Event::Phase(Phase::Listening));
        s.send(Msg::Panel);
        s.send(Msg::Save(Box::new(Settings {
            thinking: crate::settings::Thinking::High,
            ..chose_the_second()
        })));
        s.send(Msg::Close);
        s.told();
        let options = s.applied.last().unwrap();
        assert_eq!(options.thinking, othersky_core::Thinking::High);
        assert_eq!(options.share, Share::One("two".into()));
    }
}

#[test]
fn unplugging_another_screen_changes_nothing() {
    for name in [Name::X11, Name::Kde, Name::Sway, Name::Niri, Name::Gnome] {
        let mut s = Stage::with(name, TWO, Settings::default());
        s.connect();
        s.working();
        s.told();
        let before = s.applied.len();
        s.plug(ONE);
        assert_eq!((s.mood(), s.notice()), (Mood::Working, None));
        if name == Name::Kde {
            // It shares again, and only the screen it had.
            let told = s.told();
            let [Intent::Screens(options)] = &told[..] else {
                panic!("{told:?}")
            };
            assert_eq!(options.share, Share::One("one".into()));
        } else {
            assert_eq!((s.told(), s.applied.len()), (vec![], before + 1));
            assert_eq!(s.applied.last().unwrap().share, Share::Primary);
        }
    }
}

#[test]
fn the_sky_goes_home_unless_it_was_started_elsewhere() {
    let mut s = Stage::with(Name::Sway, TWO, Settings::default());
    // The person moves it to the second screen.
    let middle = [place::WINDOW[0] / 2., place::WINDOW[1] / 2.];
    s.send(Msg::Grab(middle));
    s.send(Msg::Drag(true, [middle[0] + 1700., middle[1] + 300.]));
    let home = s.privacy.sky().unwrap();
    assert!(home[0] > 1920);
    // It comes back with its screen.
    s.plug(ONE);
    assert!(s.privacy.sky().unwrap()[0] < 1920);
    s.plug(TWO);
    assert_eq!(s.privacy.sky().unwrap(), home);
    // Also when it was on all the time.
    s.connect();
    s.plug(ONE);
    s.plug(TWO);
    assert!(s.privacy.sky().unwrap()[0] < 1920, "not while it is on");
    s.power();
    assert_eq!(s.privacy.sky().unwrap(), home);
    // Started on the other screen, it stays there.
    s.told();
    s.plug(ONE);
    s.told();
    s.connect();
    s.plug(TWO);
    s.power();
    assert!(s.privacy.sky().unwrap()[0] < 1920);
}

#[test]
fn thinking_and_instructions_apply_at_once_and_the_planner_when_the_settings_close() {
    for name in EVERY {
        let mut s = Stage::ready(name);
        s.send(Msg::Panel);
        assert!(s.settings() && s.panel.up && !*s.panel.state.shut());
        s.told();
        let before = s.applied.len();
        s.send(Msg::Save(Box::new(Settings {
            instructions: "Keep it short.".into(),
            planner: true,
            thinking: crate::settings::Thinking::High,
            ..Settings::default()
        })));
        s.told();
        assert_eq!(s.applied.len(), before + 1);
        let options = s.applied.last().unwrap();
        assert_eq!(options.instructions, "Keep it short.");
        assert_eq!(options.thinking, othersky_core::Thinking::High);
        assert!(!options.planner && s.settings());
        s.send(Msg::Close);
        s.told();
        assert!(!s.settings() && !s.panel.up);
        assert_eq!(s.applied.len(), before + 2);
        assert!(s.applied.last().unwrap().planner);
        // Nothing changed, so nothing is told.
        s.send(Msg::Panel);
        s.send(Msg::Close);
        s.told();
        assert_eq!(s.applied.len(), before + 2);
    }
}

#[test]
fn the_rest_applies_at_once_and_takes_nothing_unfinished_along() {
    for name in [Name::X11, Name::Gnome, Name::Kde] {
        let mut s = Stage::with(name, TWO, Settings::default());
        s.connect();
        s.send(Msg::Panel);
        s.told();
        let had = s.applied.last().unwrap().clone();
        let before = s.applied.len();
        // Waiting for the settings to close.
        let mut prefs = Settings {
            planner: true,
            ..Settings::default()
        };
        s.send(Msg::Save(Box::new(prefs.clone())));
        s.told();
        assert_eq!(s.applied.len(), before);

        let mut expected = had.clone();
        let mut sent = before;
        for on in [!had.computer_sound, had.computer_sound] {
            prefs.share_computer_sound = on;
            expected.computer_sound = on;
            s.send(Msg::Save(Box::new(prefs.clone())));
            s.told();
            sent += 1;
            assert_eq!((s.applied.len(), s.applied.last()), (sent, Some(&expected)));
        }
        prefs.microphone = "desk".into();
        prefs.speaker = "headset".into();
        prefs.read_aloud = !prefs.read_aloud;
        prefs.quiet_minutes = Some(1);
        s.send(Msg::Save(Box::new(prefs.clone())));
        s.told();
        let now = s.applied.last().unwrap();
        assert_eq!((&*now.microphone, &*now.speaker), ("desk", "headset"));
        assert_eq!(now.read_aloud, prefs.read_aloud);
        assert_eq!(now.quiet_minutes, Some(1));
        assert_eq!((now.planner, &now.share), (false, &had.share));
        let sent = s.applied.len();

        assert!(s.settings());
        s.send(Msg::Close);
        s.told();
        assert_eq!(s.applied.len(), sent + 1);
        let options = s.applied.last().unwrap();
        assert!(options.planner);
        assert_eq!(options.microphone, "desk");
    }
}

#[test]
fn another_screen_does_not_wait_for_the_settings_to_close() {
    for name in EVERY {
        let mut s = Stage::with(name, TWO, Settings::default());
        s.connect();
        s.working();
        s.send(Msg::Panel);
        s.told();
        let had = s.applied.last().unwrap().clone();
        let before = s.applied.len();
        s.send(Msg::Save(Box::new(chose_the_second())));
        s.told();
        if name == Name::Gnome {
            // GNOME picks the screen itself, with a button of its own.
            assert_eq!(s.applied.len(), before);
            continue;
        }
        let expected = othersky_core::Options {
            share: Share::One("two".into()),
            ..had
        };
        assert_eq!(s.applied.len(), before + 1, "{name:?}");
        assert_eq!(s.applied.last(), Some(&expected), "{name:?}");
        assert!(s.settings());
    }
}

#[test]
fn choosing_the_screen_it_already_sees_restarts_nothing() {
    use crate::app::{Fresh, Topic};
    for name in EVERY.into_iter().filter(|n| *n != Name::Gnome) {
        let mut s = Stage::with(name, TWO, Settings::default());
        s.connect();
        s.send(Msg::Panel);
        s.send(Msg::Save(Box::new(Settings {
            screens: vec!["one".into()],
            ..Settings::default()
        })));
        s.told();
        let share = |s: &Stage| s.applied.last().unwrap().share.clone();
        assert_eq!(share(&s), Share::One("one".into()), "{name:?}");
        assert_eq!(s.panel.state.fresh, Fresh::On, "{name:?}");
        s.send(Msg::Save(Box::new(chose_the_second())));
        s.told();
        assert_eq!(share(&s), Share::One("two".into()), "{name:?}");
        assert_eq!(s.panel.state.fresh, Fresh::Restarting, "{name:?}");
        s.event(Event::Phase(Phase::Connecting));
        s.event(Event::Phase(Phase::Listening));
        assert_eq!(s.panel.state.fresh, Fresh::Has(Topic::Screen));
    }
}

#[test]
fn quitting_keeps_the_instructions_that_were_being_written() {
    for name in EVERY {
        let mut s = Stage::new(name);
        s.send(Msg::Panel);
        s.panel.state.notes = rune::TextEdit::new("Keep it short.");
        if s.quirks().sees == Sees::Everything {
            s.send(Msg::Click(true))
        }
        let at = [place::WINDOW[0] / 2., place::WINDOW[1] / 2.];
        s.send(Msg::Quit(Some(at)));
        assert_eq!(s.told(), [Intent::Quit], "{name:?}");
        assert!(s.m.quit, "{name:?}");
        let kept = Settings::load(s._dir.path(), true).instructions;
        assert_eq!(kept, "Keep it short.", "{name:?}");
    }
}

#[test]
fn the_settings_stay_open_and_say_how_far_a_restart_is() {
    use crate::app::{Fresh, Topic};
    let think = |s: &mut Stage, thinking| {
        s.send(Msg::Save(Box::new(Settings {
            thinking,
            ..Settings::default()
        })))
    };
    let phase = |s: &mut Stage, phase| s.event(Event::Phase(phase));
    use crate::settings::Thinking;
    for name in EVERY {
        let mut s = Stage::ready(name);
        s.send(Msg::Panel);
        assert_eq!(s.panel.state.fresh, Fresh::On);
        think(&mut s, Thinking::High);
        assert_eq!(s.panel.state.fresh, Fresh::Restarting);
        // What the old session still had to say.
        phase(&mut s, Phase::Listening);
        assert_eq!(s.panel.state.fresh, Fresh::Restarting);
        phase(&mut s, Phase::Connecting);
        assert_eq!((s.mood(), s.settings()), (Mood::Connecting, true));
        // Changed again before the first one was there.
        think(&mut s, Thinking::Medium);
        phase(&mut s, Phase::Connecting);
        phase(&mut s, Phase::Listening);
        assert_eq!(s.panel.state.fresh, Fresh::Has(Topic::Thinking));
        assert_eq!((s.mood(), s.settings()), (Mood::Listening, true));
        s.wait(2500);
        assert_eq!(s.panel.state.fresh, Fresh::On);
        // The same one again is no change.
        s.told();
        let sent = s.applied.len();
        think(&mut s, Thinking::Medium);
        s.told();
        assert_eq!((s.applied.len(), s.panel.state.fresh), (sent, Fresh::On));
        // It fails, so it is off, and the next change starts nothing.
        think(&mut s, Thinking::Low);
        phase(&mut s, Phase::Connecting);
        phase(&mut s, Phase::Off);
        assert_eq!((s.mood(), s.panel.state.fresh), (Mood::Off, Fresh::Off));
        think(&mut s, Thinking::High);
        assert_eq!(s.told(), []);
        assert_eq!((s.mood(), s.panel.state.fresh), (Mood::Off, Fresh::Off));
    }
}

#[test]
fn the_settings_make_room_for_the_desktops_own_question() {
    for name in EVERY {
        let mut s = Stage::ready(name);
        s.send(Msg::Panel);
        s.send(Msg::Save(Box::new(Settings {
            thinking: crate::settings::Thinking::High,
            ..Settings::default()
        })));
        s.event(Event::Phase(Phase::Connecting));
        // It can take a while without anyone being asked.
        s.wait(10_000);
        assert!(s.settings());
        s.event(Event::DesktopAsks);
        assert_eq!((s.settings(), s.mood()), (false, Mood::Connecting));
    }
}

#[test]
fn phrases_apply_once_they_are_typed() {
    let mut s = Stage::ready(Name::X11);
    s.send(Msg::Panel);
    let mut prefs = Settings {
        voice_start: true,
        ..Settings::default()
    };
    s.send(Msg::Save(Box::new(prefs.clone())));
    s.told();
    // Listening for them starts and stops at once.
    let phrases = |s: &Stage| s.applied.last().unwrap().phrases.clone();
    let first = phrases(&s).unwrap();
    let before = s.applied.len();
    for typed in ["h", "he", "hey sky"] {
        prefs.start_phrase = typed.into();
        s.send(Msg::Save(Box::new(prefs.clone())));
    }
    s.told();
    assert_eq!(s.applied.len(), before);
    // Another switch doesn't take a half typed one along.
    prefs.read_aloud = !prefs.read_aloud;
    s.send(Msg::Save(Box::new(prefs.clone())));
    s.told();
    assert_eq!(phrases(&s), Some(first.clone()));
    for _ in 0..2 {
        s.send(Msg::Phrased);
        s.told();
    }
    assert_eq!(s.applied.len(), before + 2);
    assert_eq!(phrases(&s), Some(["hey sky".into(), first[1].clone()]));
    // Closing them in the middle counts as finished.
    prefs.stop_phrase = "bye sky".into();
    s.send(Msg::Save(Box::new(prefs.clone())));
    s.send(Msg::Close);
    s.told();
    assert_eq!(phrases(&s), Some(["hey sky".into(), "bye sky".into()]));
    s.send(Msg::Panel);
    prefs.voice_start = false;
    s.send(Msg::Save(Box::new(prefs)));
    s.told();
    assert_eq!(phrases(&s), None);
}

#[test]
fn a_click_elsewhere_closes_the_settings_and_their_button_does_not_open_them_again() {
    let mut s = Stage::new(Name::X11);
    s.send(Msg::Panel);
    s.send(Msg::Blur);
    s.wait(100);
    s.send(Msg::Focus);
    s.wait(500);
    assert!(s.settings(), "the focus came back");
    s.send(Msg::Blur);
    s.wait(200);
    assert!(!s.settings());
    s.send(Msg::Panel);
    assert!(!s.settings(), "that press closed them");
    s.send(Msg::Panel);
    assert!(s.settings());
    s.send(Msg::Panel);
    assert!(!s.settings());
}

#[test]
fn typing_and_settings_take_turns() {
    for name in EVERY {
        let mut s = Stage::ready(name);
        s.send(Msg::Type);
        assert!(s.typing() && !s.settings());
        assert!(s.privacy.private_keys(), "Skydive can't type there");
        s.send(Msg::Panel);
        assert!(s.settings() && !s.typing());
        assert!(!s.privacy.private_keys(), "{name:?}");
        s.send(Msg::Type);
        assert!(s.typing() && !s.settings());
        s.send(Msg::Close);
        assert!(!s.typing() && !s.settings());
        assert!(!s.panel.up);
    }
}

#[test]
fn a_message_that_comes_or_goes_leaves_the_keyboard_with_the_typing_field() {
    for name in EVERY {
        let mut s = Stage::ready(name);
        let by_click = s.quirks().field.loses_keys();
        assert_eq!(s.notice.up, by_click, "{name:?}");
        s.event(Event::Trouble(Trouble::OffLimits(OffLimits::Terminal)));
        assert!(s.notice.up && s.notice().is_some());
        s.told();
        s.send(Msg::Type);
        let still = s.orders.try_iter().any(|i| i == Intent::Typing(true));
        assert_eq!(still, by_click, "{name:?}");
        assert_eq!((s.typing(), s.notice()), (true, None), "{name:?}");
        assert_eq!(s.notice.up, by_click, "{name:?}");
    }
}

#[test]
fn a_notice_goes_once_the_pointer_has_been_on_it() {
    let mut s = Stage::ready(Name::X11);
    s.event(Event::Trouble(Trouble::OffLimits(OffLimits::Terminal)));
    s.wait(60_000);
    assert_eq!(s.notice(), Some("I can’t use terminals."));
    s.send(Msg::NoticeHover(true));
    s.wait(5000);
    assert!(s.notice().is_some());
    s.send(Msg::NoticeHover(false));
    assert_eq!(s.notice(), None);
    assert_eq!(s.mood(), Mood::Listening);
    // A click on this one does nothing but close it.
    s.event(Event::Trouble(Trouble::OffLimits(OffLimits::JustYou)));
    s.send(Msg::Help(0));
    assert_eq!((s.told(), s.notice()), (vec![], None));
    assert!(!s.settings());
}

#[test]
fn a_notice_leads_to_what_helps() {
    let start = |t| {
        let mut s = Stage::new(Name::Sway);
        s.event(Event::Trouble(t));
        let page = s.notice.state.page;
        s.send(Msg::Help(page));
        assert_eq!(s.notice(), None);
        let page = s.settings().then_some(page);
        (s.told(), page)
    };
    assert_eq!(start(Trouble::SignIn), (vec![Intent::SignIn], None));
    assert_eq!(start(Trouble::Lost), (vec![Intent::Start], None));
    assert_eq!(start(Trouble::Microphone), (vec![], Some(2)));
    assert_eq!(start(Trouble::Quiet(3)), (vec![], None));
    // Before there was a picture, it is the desktop that said no.
    assert_eq!(start(Trouble::Screen), (vec![Intent::Start], None));
    let mut s = Stage::new(Name::X11);
    s.event(Event::Trouble(Trouble::Screen));
    s.send(Msg::Help(3));
    assert!(s.settings());
}

#[test]
fn starting_it_again_shows_where_it_is() {
    let mut s = Stage::new(Name::X11);
    s.send(Msg::Again);
    assert!(s.sky.state.reveal && !s.settings());
    s.wait(2100);
    assert!(!s.sky.state.reveal);
    let hidden = Settings {
        show_when_off: false,
        ..Settings::default()
    };
    drop(s);
    let mut s = Stage::with(Name::X11, ONE, hidden);
    assert!(!s.sky.up);
    s.send(Msg::Again);
    assert!(s.settings());
    s.power();
    assert!(s.sky.up);
    s.power();
    assert!(!s.sky.up);
}

#[test]
fn a_shortcut_does_nothing_else_while_a_new_one_is_chosen() {
    for name in EVERY {
        let mut s = Stage::ready(name);
        s.send(Msg::Panel);
        s.send(Msg::Record(true));
        s.send(Msg::Toggle);
        assert_eq!(s.told(), [], "{name:?}");
        s.send(Msg::ToggleMute);
        assert_eq!(s.told(), [], "the same keys again, so they stay");
        s.send(Msg::ToggleMute);
        assert_eq!(s.told(), [Intent::Mute(true)]);
        s.send(Msg::Record(false));
        for (key, state) in [("Ctrl", 0), ("Alt", 4), ("K", 12)] {
            s.send(Msg::Pressed(key.into(), state, true))
        }
        assert_eq!(s.panel.state.shortcuts.row(0).keys, "Ctrl+Alt+K");
        s.send(Msg::Toggle);
        assert_eq!(s.told(), [Intent::Stop]);
    }
}
