//! Drive the real client against a pretend portal that reports the mouse late, as GNOME does.
use super::*;
use crate::{Backend, Landing, Miss, Person};
use othersky_core::{Action, Axis, Axis::*, Event, Held, OffLimits, Pace, Screen};
use othersky_portal::Monitor;
use othersky_windows::Target;
use std::{
    collections::VecDeque,
    sync::{Mutex, mpsc},
};

#[derive(Default)]
struct Privacy {
    keys: AtomicBool,
    pressed: Mutex<Vec<[i32; 2]>>,
}
impl Limits for Privacy {
    fn private_at(&self, at: [i32; 2]) -> bool {
        at[0] >= 600
    }
    fn private_keys(&self) -> bool {
        self.keys.load(Ordering::Acquire)
    }
    fn pressing(&self, at: [i32; 2]) {
        self.pressed.lock().unwrap().push(at)
    }
}
struct Says(&'static str);
impl Windows for Says {
    fn focused(&mut self) -> Target {
        Target::App(self.0.into())
    }
    fn at(&mut self, _: [i32; 2]) -> Target {
        self.focused()
    }
}

/// How the pretend desktop treats the mouse.
#[derive(Clone, Copy)]
enum Mouse {
    /// It goes where it is sent, and that is reported this much later.
    Late(u64),
    /// The same, and it is hidden while someone types, as on Plasma. Then no place is reported.
    Hidden(u64),
    /// It stops just inside the screen on its way in, as on Plasma.
    Short,
    /// It stays where it is.
    Stuck,
    /// The person pulls it away once a button is down.
    Pulled,
}

const LEFT: i32 = 100;
const TOP: i32 = 50;

struct Fixture {
    hands: Rules<Portal>,
    limits: Arc<Privacy>,
    layout: Layout,
    go: AtomicBool,
    events: mpsc::Receiver<Message>,
}
impl Fixture {
    fn new(mouse: Mouse, app: &'static str) -> Result<Self> {
        Self::on(Desktop::Gnome, mouse, app)
    }
    fn on(desktop: Desktop, mouse: Mouse, app: &'static str) -> Result<Self> {
        let monitor = Monitor {
            node: 1,
            id: "shared".into(),
            mapping: None,
            rect: [LEFT, TOP, 800, 600],
        };
        let video = std::fs::File::open("/dev/null")?.into();
        let (grant, mut calls) = Grant::new(monitor, None, video, Way::Bus);
        *grant.pointer.lock().unwrap() = Some([300., 300.]);
        let grant = Arc::new(grant);
        let limits = Arc::new(Privacy::default());
        let hands = hands(desktop, &grant, limits.clone(), app);
        let (tx, events) = mpsc::channel();
        let weak = Arc::downgrade(&grant);
        thread::spawn(move || {
            let mut late = VecDeque::new();
            let mut pulled = false;
            let mut entered = false;
            loop {
                let Some(grant) = weak.upgrade() else {
                    return;
                };
                while let Ok((event, reply)) = calls.try_recv() {
                    let now = Instant::now();
                    match (&event, mouse) {
                        (_, Mouse::Stuck) => {}
                        (Message::Motion(x, y), _) if !pulled => {
                            let ms = match mouse {
                                Mouse::Late(ms) | Mouse::Hidden(ms) => ms,
                                _ => 0,
                            };
                            let mut at = [*x as f32 + LEFT as f32, *y as f32 + TOP as f32];
                            if matches!(mouse, Mouse::Short) && !entered {
                                at[0] = LEFT as f32 + 20.;
                                entered = true;
                            }
                            late.push_back((Some(at), now + Duration::from_millis(ms)));
                        }
                        (Message::Button(_, true), Mouse::Pulled) => {
                            pulled = true;
                            late.push_back((Some([500., 600.]), now + Duration::from_millis(40)));
                        }
                        (Message::Key(_, true) | Message::Symbol(_, true), Mouse::Hidden(ms)) => {
                            late.push_back((None, now + Duration::from_millis(ms)))
                        }
                        _ => {}
                    }
                    let _ = tx.send(event);
                    let _ = reply.send(true);
                }
                while let Some(&(at, due)) = late.front()
                    && due <= Instant::now()
                {
                    *grant.pointer.lock().unwrap() = at;
                    late.pop_front();
                }
                drop(grant);
                thread::sleep(Duration::from_millis(1));
            }
        });
        Ok(Self {
            hands,
            limits,
            layout: Layout {
                epoch: 1,
                size: [800, 600],
                screen: Screen {
                    id: "shared".into(),
                    name: "shared".into(),
                    desktop: [LEFT, TOP, 800, 600],
                },
            },
            go: AtomicBool::new(true),
            events,
        })
    }
    fn run(&mut self, action: Action, pace: Pace) -> Result<Landing, Miss> {
        self.hands.run(&action, &self.layout, pace, &self.go)
    }
    /// What the desktop got since the last time, with the moves of one glide as one.
    fn got(&self) -> Vec<Message> {
        let mut events: Vec<Message> = vec![];
        for event in self.events.try_iter() {
            if matches!(event, Message::Motion(..))
                && matches!(events.last(), Some(Message::Motion(..)))
            {
                events.pop();
            }
            events.push(event);
        }
        events
    }
}
fn hands(
    desktop: Desktop,
    grant: &Arc<Grant>,
    limits: Arc<Privacy>,
    app: &'static str,
) -> Rules<Portal> {
    let desk = Portal {
        quirks: Quirks::of(desktop),
        grant: grant.clone(),
        transport: Transport::Bus,
        windows: Some(Box::new(Says(app))),
        terminals: Terminals::installed(),
    };
    rules(desk, limits, None)
}
fn click(x: f32) -> Action {
    Action::Click {
        at: [At(x), At(80.)],
        button: Button::Left,
        times: 1,
    }
}
const HERE: [Axis; 2] = [Stay; 2];
const DOWN: Message = Message::Button(272, true);
const UP: Message = Message::Button(272, false);

#[test]
fn every_action_reaches_a_desktop_that_reports_late() -> Result<()> {
    let mut f = Fixture::new(Mouse::Late(40), "editor")?;
    let landing = f.run(click(90.), Pace::Balanced)?;
    assert_eq!(landing.pointer, [90., 80.]);
    assert_eq!(f.got(), [Message::Motion(90., 80.), DOWN, UP]);
    assert_eq!(*f.limits.pressed.lock().unwrap(), [[190, 130]; 2]);
    f.run(
        Action::Drag {
            from: HERE,
            to: Some([At(210.), Stay]),
            button: Button::Left,
        },
        Pace::Fastest,
    )?;
    assert_eq!(f.got(), [DOWN, Message::Motion(210., 80.), UP]);
    f.run(Action::Move([By(10.), By(-5.)]), Pace::Fastest)?;
    assert_eq!(f.got(), [Message::Motion(220., 75.)]);
    f.run(
        Action::Scroll {
            at: HERE,
            right: 1,
            down: -2,
        },
        Pace::Fastest,
    )?;
    assert_eq!(
        f.got(),
        [Message::Scroll(false, -2), Message::Scroll(true, 1)]
    );
    // Literal text must not become a shortcut under a held modifier.
    f.run(Action::Hold(Held::Key("ctrl".into())), Pace::Fastest)?;
    assert_eq!(f.hands.held(), ["ctrl"]);
    f.run(Action::Type("中\n".into()), Pace::Fastest)?;
    f.run(Action::Release(None), Pace::Fastest)?;
    f.run(
        Action::Chord(vec!["shift".into(), "f5".into()]),
        Pace::Fastest,
    )?;
    let symbol = 0x0100_4e2d;
    assert_eq!(
        f.got(),
        [
            Message::Key(29, true),
            Message::Key(29, false),
            Message::Symbol(symbol, true),
            Message::Symbol(symbol, false),
            Message::Key(28, true),
            Message::Key(28, false),
            Message::Key(29, true),
            Message::Key(29, false),
            Message::Key(42, true),
            Message::Key(63, true),
            Message::Key(63, false),
            Message::Key(42, false),
        ]
    );
    // The last reports come in while nothing runs.
    for _ in 0..30 {
        assert_eq!(f.hands.person(), Person::default());
        thread::sleep(Duration::from_millis(10));
    }
    Ok(())
}

#[test]
fn private_places_and_a_stop_leave_nothing_held() -> Result<()> {
    let mut f = Fixture::new(Mouse::Late(10), "editor")?;
    f.run(click(90.), Pace::Fastest)?;
    f.got();
    let drag = |button, to| Action::Drag {
        from: HERE,
        to,
        button,
    };
    for action in [
        click(510.),
        Action::Move([At(510.), Stay]),
        drag(Button::Left, Some([At(510.), Stay])),
    ] {
        assert!(matches!(
            f.run(action, Pace::Fastest),
            Err(Miss::OffLimits(OffLimits::JustYou))
        ));
        assert_eq!(f.got(), []);
    }
    f.run(Action::Hold(Held::Key("shift".into())), Pace::Fastest)?;
    f.run(drag(Button::Right, None), Pace::Fastest)?;
    f.limits.keys.store(true, Ordering::Release);
    assert!(matches!(
        f.run(Action::Press("a".into()), Pace::Fastest),
        Err(Miss::OffLimits(OffLimits::JustYou))
    ));
    assert!(f.hands.held().is_empty());
    assert_eq!(
        f.got(),
        [
            Message::Key(42, true),
            Message::Button(273, true),
            Message::Button(273, false),
            Message::Key(42, false),
        ]
    );
    f.limits.keys.store(false, Ordering::Release);
    f.run(drag(Button::Left, None), Pace::Fastest)?;
    f.go.store(false, Ordering::Release);
    assert!(matches!(
        f.run(Action::Release(None), Pace::Fastest),
        Err(Miss::Stopped)
    ));
    assert_eq!(f.got(), [DOWN, UP]);
    Ok(())
}

#[test]
fn a_terminal_gets_modifiers_and_nothing_else() -> Result<()> {
    let mut f = Fixture::new(Mouse::Late(10), "kitty")?;
    f.run(Action::Move([At(90.), At(80.)]), Pace::Fastest)?;
    f.run(Action::Hold(Held::Key("alt".into())), Pace::Fastest)?;
    f.run(Action::Press("tab".into()), Pace::Fastest)?;
    f.run(Action::Release(None), Pace::Fastest)?;
    assert_eq!(
        f.got(),
        [
            Message::Motion(90., 80.),
            Message::Key(56, true),
            Message::Key(15, true),
            Message::Key(15, false),
            Message::Key(56, false),
        ]
    );
    for action in [
        click(90.),
        Action::Drag {
            from: HERE,
            to: Some([By(20.), Stay]),
            button: Button::Left,
        },
        Action::Scroll {
            at: HERE,
            right: 0,
            down: 1,
        },
        Action::Press("enter".into()),
        Action::Type("a".into()),
    ] {
        assert!(
            matches!(
                f.run(action.clone(), Pace::Fastest),
                Err(Miss::OffLimits(OffLimits::Terminal))
            ),
            "{action:?}"
        );
        assert!(f.got().iter().all(|e| matches!(e, Message::Motion(..))));
    }
    Ok(())
}

#[test]
fn the_person_pulls_the_mouse_away_mid_drag() -> Result<()> {
    let mut f = Fixture::new(Mouse::Pulled, "editor")?;
    let (tx, owners) = mpsc::channel();
    f.hands.on_pointer(Box::new(move |event| {
        if let Event::Borrowed(ours) = event {
            let _ = tx.send(ours);
        }
    }));
    let start = Instant::now();
    let result = f.run(
        Action::Drag {
            from: [At(90.), At(80.)],
            to: Some([At(400.), At(80.)]),
            button: Button::Left,
        },
        Pace::Easy,
    );
    assert!(matches!(result, Err(Miss::Failed(_))));
    assert!(f.hands.person().moved.is_some_and(|t| t > start));
    thread::sleep(Duration::from_millis(20));
    let got = f.got();
    assert_eq!(got.first(), Some(&Message::Motion(90., 80.)));
    assert_eq!(got.last(), Some(&UP));
    assert_eq!(owners.try_iter().collect::<Vec<_>>(), [true, false]);
    Ok(())
}

#[test]
fn no_press_where_the_mouse_never_arrived() -> Result<()> {
    let mut f = Fixture::new(Mouse::Stuck, "editor")?;
    let start = Instant::now();
    assert!(matches!(
        f.run(click(90.), Pace::Fastest),
        Err(Miss::Failed(_))
    ));
    assert!(start.elapsed() < Duration::from_millis(600));
    assert_eq!(f.got(), [Message::Motion(90., 80.)]);
    Ok(())
}

#[test]
fn a_click_and_a_scroll_land_where_skydive_typed_though_the_mouse_is_hidden() -> Result<()> {
    let mut f = Fixture::new(Mouse::Hidden(10), "editor")?;
    f.run(click(90.), Pace::Fastest)?;
    for _ in 0..2 {
        f.run(Action::Type("a".into()), Pace::Fastest)?;
        thread::sleep(Duration::from_millis(50));
        assert_eq!(f.hands.person(), Person::default());
        f.got();
        f.run(
            Action::Scroll {
                at: HERE,
                right: 0,
                down: 1,
            },
            Pace::Fastest,
        )?;
        f.run(
            Action::Click {
                at: HERE,
                button: Button::Left,
                times: 1,
            },
            Pace::Fastest,
        )?;
        assert_eq!(f.got(), [Message::Scroll(false, 1), DOWN, UP]);
    }
    // A place of the person's own still counts as soon as there is one.
    *f.hands.desk.grant.pointer.lock().unwrap() = Some([700., 500.]);
    assert!(
        f.run(
            Action::Click {
                at: HERE,
                button: Button::Left,
                times: 1,
            },
            Pace::Fastest,
        )
        .is_err()
    );
    assert_eq!(f.got(), []);
    Ok(())
}

#[test]
fn plasma_gets_a_second_push_when_the_first_stops_at_the_edge() -> Result<()> {
    let mut f = Fixture::on(Desktop::Kde, Mouse::Short, "editor")?;
    // The person left it on another screen.
    *f.hands.desk.grant.pointer.lock().unwrap() = Some([50., 300.]);
    let before = f.hands.person();
    f.run(click(90.), Pace::Easy)?;
    let to = || Message::Motion(90., 80.);
    assert_eq!(
        f.events.try_iter().collect::<Vec<_>>(),
        [to(), to(), DOWN, UP]
    );
    assert_eq!(f.hands.person(), before);
    Ok(())
}

#[test]
fn named_shortcuts_are_the_desktops_own_keys() -> Result<()> {
    let (ctrl, alt, logo) = (29, 56, 125);
    let (d, f2, left, right, page_up, page_down) = (32, 60, 105, 106, 104, 109);
    for (desktop, name, keys) in [
        (Desktop::Gnome, "spotlight", &[logo][..]),
        (Desktop::Gnome, "show_desktop", &[ctrl, logo, d]),
        (Desktop::Gnome, "space_left", &[logo, page_up]),
        (Desktop::Gnome, "space_right", &[logo, page_down]),
        (Desktop::Kde, "spotlight_window", &[alt, f2]),
        (Desktop::Kde, "show_desktop", &[logo, d]),
        (Desktop::Kde, "space_left", &[ctrl, logo, left]),
        (Desktop::Kde, "space_right", &[ctrl, logo, right]),
    ] {
        // They work from a terminal too.
        let mut f = Fixture::on(desktop, Mouse::Late(1), "kitty")?;
        f.run(Action::Shortcut(name.into()), Pace::Fastest)?;
        let down = keys.iter().map(|key| Message::Key(*key, true));
        let up = keys.iter().rev().map(|key| Message::Key(*key, false));
        assert_eq!(f.got(), down.chain(up).collect::<Vec<_>>(), "{name}");
    }
    Ok(())
}
