use anyhow::Result;
use othersky_core::{Action::*, Axis::*, Button::Left, Held, Layout, Pace, Screen};
use othersky_core::{Limits, OffLimits};
use othersky_hands::{Hands, Miss, Person, RealKeys};
use std::sync::Arc;
use std::{
    sync::atomic::{AtomicBool, AtomicU32, Ordering},
    thread,
    time::{Duration, Instant},
};
use x11rb::{
    connection::Connection,
    protocol::{Event, xinput as xi, xproto::*, xtest},
    rust_connection::RustConnection,
};
use xkeysym::Keysym;

#[derive(Default)]
struct Privacy {
    private: AtomicBool,
    boundary: AtomicU32,
    remaining: AtomicU32,
}
impl Limits for Privacy {
    fn private_at(&self, [x, _]: [i32; 2]) -> bool {
        let edge = self.boundary.load(Ordering::Relaxed);
        self.private.load(Ordering::Relaxed) || (edge != 0 && x >= edge as i32)
    }
    fn private_keys(&self) -> bool {
        let left = self.remaining.load(Ordering::Relaxed);
        self.private.load(Ordering::Relaxed)
            || (left > 0 && (left == 1 || self.remaining.fetch_sub(1, Ordering::Relaxed) == 1))
    }
    fn pressing(&self, _: [i32; 2]) {
        panic!("X11 says whose click it was, so this could only make the person's look like ours");
    }
}
const HERE: [othersky_core::Axis; 2] = [Stay, Stay];

fn events(c: &RustConnection) -> Result<Vec<Event>> {
    c.get_input_focus()?.reply()?;
    let mut events = vec![];
    while let Some(e) = c.poll_for_event()? {
        events.push(e)
    }
    Ok(events)
}

#[test]
#[ignore = "run via crates/hands/tests/private-x.sh on a private X server"]
fn received_input() -> Result<()> {
    assert_eq!(std::env::var("HANDS_PRIVATE_X")?, std::env::var("DISPLAY")?);
    assert!(
        std::env::var("DISPLAY")?
            .trim_start_matches(':')
            .parse::<u32>()?
            > 0
    );
    let (c, screen) = x11rb::connect(None)?;
    let root = c.setup().roots[screen].root;
    let window = c.generate_id()?;
    let mask = EventMask::KEY_PRESS
        | EventMask::KEY_RELEASE
        | EventMask::BUTTON_PRESS
        | EventMask::BUTTON_RELEASE
        | EventMask::POINTER_MOTION;
    c.create_window(
        0,
        window,
        root,
        0,
        0,
        800,
        600,
        0,
        WindowClass::INPUT_OUTPUT,
        0,
        &CreateWindowAux::new().override_redirect(1).event_mask(mask),
    )?
    .check()?;
    c.map_window(window)?.check()?;
    c.set_input_focus(InputFocus::PARENT, window, 0u32)?
        .check()?;
    let layout = Layout {
        epoch: 1,
        size: [800, 600],
        screen: Screen {
            id: "x".into(),
            name: "x".into(),
            desktop: [0, 0, 800, 600],
        },
    };
    let go = AtomicBool::new(true);
    let privacy = Arc::new(Privacy::default());
    let mut h = Hands::open(privacy.clone())?;
    let mut real = RealKeys::open(&[9, 36])?;
    let run = |h: &mut Hands, a| h.run(&a, &layout, Pace::Fastest, &go);
    run(&mut h, Move([At(400.), At(300.)]))?;
    assert_eq!(h.person(), Person::default());
    events(&c)?;
    let mut cropped = layout.clone();
    cropped.screen.desktop[2] = 500;
    cropped.size[0] = 500;
    assert!(
        h.run(
            &Click {
                at: [By(120.), Stay],
                button: Left,
                times: 1
            },
            &cropped,
            Pace::Fastest,
            &go
        )
        .is_err()
    );
    assert!(events(&c)?.is_empty());
    // The mouse starts on another monitor. It gets to the shared one and moves only there.
    let mut beside = layout.clone();
    beside.screen.desktop = [420, 0, 380, 200];
    beside.size = [380, 200];
    for pace in [Pace::Easy, Pace::Balanced] {
        run(&mut h, Move([At(400.), At(500.)]))?;
        events(&c)?;
        let landing = h.run(&Move([At(320.), At(170.)]), &beside, pace, &go)?;
        assert_eq!(landing.pointer, [320., 170.]);
        for event in events(&c)? {
            if let Event::MotionNotify(m) = event {
                assert!(m.root_x >= 420 && m.root_y < 200);
            }
        }
    }
    run(&mut h, Move([At(400.), At(300.)]))?;
    events(&c)?;
    run(&mut h, Chord(vec!["control".into(), "A".into()]))?;
    let log = events(&c)?;
    assert!(log.iter().any(|e|matches!(e,Event::KeyPress(k) if k.detail==24 && k.state.contains(KeyButMask::SHIFT|KeyButMask::CONTROL))));
    use x11rb::protocol::xkb;
    xkb::use_extension(&c, 1, 0)?.reply()?;
    for (layout, variant, code, group) in [
        ("de", "", 29, 0),
        ("us", "dvorak", 61, 0),
        ("ru,fr", "", 25, 1),
        ("fr", "", 25, 0),
    ] {
        assert!(
            std::process::Command::new("setxkbmap")
                .args(["-layout", layout, "-variant", variant])
                .status()?
                .success()
        );
        events(&c)?;
        run(&mut h, Chord(vec!["ctrl".into(), "z".into()]))?;
        assert!(
            events(&c)?.iter().any(|e| matches!(e, Event::KeyPress(k)
            if k.detail == code && k.state.contains(KeyButMask::CONTROL)
                && u16::from(k.state) >> 13 == group)),
            "{layout} {variant}"
        );
        assert_eq!(xkb::get_state(&c, 256)?.reply()?.group, xkb::Group::M1);
        run(&mut h, Hold(Held::Key("z".into())))?;
        assert!(
            events(&c)?
                .iter()
                .any(|e| matches!(e, Event::KeyPress(k) if k.detail == 52))
        );
        run(&mut h, Release(None))?;
    }
    assert!(h.held().is_empty());
    run(&mut h, Hold(Held::Key("ctrl".into())))?;
    run(
        &mut h,
        Drag {
            from: HERE,
            to: None,
            button: Left,
        },
    )?;
    run(&mut h, Move([By(80.), Stay]))?;
    assert_eq!(h.held(), ["ctrl"]);
    run(&mut h, Release(None))?;
    let log = events(&c)?;
    let path: Vec<_> = log
        .iter()
        .filter_map(|e| match e {
            Event::MotionNotify(m)
                if m.state.contains(KeyButMask::CONTROL | KeyButMask::BUTTON1) =>
            {
                Some(m.root_x)
            }
            _ => None,
        })
        .collect();
    eprintln!("ctrl + button 1 drag x positions {path:?}");
    assert!(path.len() >= 8 && path.last() == Some(&480));
    assert!(log.iter().any(|e| matches!(e, Event::ButtonRelease(_))));
    assert!(log.iter().any(|e| matches!(e, Event::KeyRelease(_))));
    run(
        &mut h,
        Scroll {
            at: HERE,
            right: 1,
            down: 2,
        },
    )?;
    let buttons: Vec<_> = events(&c)?
        .into_iter()
        .filter_map(|e| {
            if let Event::ButtonPress(b) = e {
                Some(b.detail)
            } else {
                None
            }
        })
        .collect();
    assert_eq!(buttons, [5, 5, 7]);

    let class = |name: &str| -> Result<()> {
        let value = format!("client\0{name}\0");
        c.change_property(
            PropMode::REPLACE,
            window,
            AtomEnum::WM_CLASS,
            AtomEnum::STRING,
            8,
            value.len() as u32,
            value.as_bytes(),
        )?
        .check()?;
        Ok(())
    };
    let click = Click {
        at: HERE,
        button: Left,
        times: 1,
    };
    class("Othersky")?;
    run(&mut h, click.clone())?;
    run(&mut h, Type("a".into()))?;
    let log = events(&c)?;
    assert!(log.iter().any(|e| matches!(e, Event::ButtonPress(_))));
    assert!(log.iter().any(|e| matches!(e, Event::KeyPress(_))));
    // Switch while connected. The app must still receive a logical left click.
    let mut buttons = c.get_pointer_mapping()?.reply()?.map;
    buttons.swap(0, 2);
    assert_eq!(
        c.set_pointer_mapping(&buttons)?.reply()?.status,
        MappingStatus::SUCCESS
    );
    run(&mut h, click.clone())?;
    let swapped = events(&c)?;
    assert!(
        swapped
            .iter()
            .any(|e| matches!(e, Event::ButtonPress(b) if b.detail == 1))
    );
    assert!(
        swapped
            .iter()
            .any(|e| matches!(e, Event::ButtonRelease(b) if b.detail == 1))
    );
    buttons.swap(0, 2);
    assert_eq!(
        c.set_pointer_mapping(&buttons)?.reply()?.status,
        MappingStatus::SUCCESS
    );
    for page in ["Account", "Question", "Talk or type"] {
        privacy.private.store(true, Ordering::Relaxed);
        for action in [click.clone(), Press("return".into()), Type("yes".into())] {
            assert!(
                matches!(
                    run(&mut h, action),
                    Err(Miss::OffLimits(OffLimits::JustYou))
                ),
                "{page}"
            );
        }
        assert!(
            !events(&c)?
                .iter()
                .any(|e| matches!(e, Event::ButtonPress(_) | Event::KeyPress(_)))
        );
    }
    privacy.private.store(false, Ordering::Relaxed);
    privacy.remaining.store(4, Ordering::Relaxed);
    assert!(matches!(
        run(&mut h, Type("abc".into())),
        Err(Miss::OffLimits(OffLimits::JustYou))
    ));
    assert_eq!(
        events(&c)?
            .iter()
            .filter(|e| matches!(e, Event::KeyPress(_)))
            .count(),
        1
    );
    privacy.remaining.store(0, Ordering::Relaxed);
    privacy.boundary.store(500, Ordering::Relaxed);
    assert!(matches!(
        run(
            &mut h,
            Drag {
                from: HERE,
                to: Some([At(600.), Stay]),
                button: Left
            }
        ),
        Err(Miss::OffLimits(OffLimits::JustYou))
    ));
    assert!(
        !events(&c)?
            .iter()
            .any(|e| matches!(e, Event::ButtonPress(_)))
    );
    // With nothing held, the mouse may pass over a private place.
    run(&mut h, Move([At(600.), Stay]))?;
    run(&mut h, Move([At(480.), Stay]))?;
    events(&c)?;
    run(&mut h, Hold(Held::Button(Left, HERE)))?;
    assert!(matches!(
        run(&mut h, Move([At(600.), Stay])),
        Err(Miss::OffLimits(OffLimits::JustYou))
    ));
    for event in events(&c)? {
        if let Event::MotionNotify(m) = event {
            assert!(m.root_x < 500)
        }
    }
    privacy.boundary.store(0, Ordering::Relaxed);
    run(&mut h, Hold(Held::Button(Left, HERE)))?;
    privacy.private.store(true, Ordering::Relaxed);
    assert!(matches!(
        run(&mut h, Release(None)),
        Err(Miss::OffLimits(OffLimits::JustYou))
    ));
    assert!(
        !c.query_pointer(root)?
            .reply()?
            .mask
            .contains(KeyButMask::BUTTON1)
    );
    privacy.private.store(false, Ordering::Relaxed);
    for terminal in ["XTerm", "xTeRm", "FixtureClass", "fixture-program"] {
        class(terminal)?;
        events(&c)?;
        for action in [
            click.clone(),
            Press("enter".into()),
            Type("a".into()),
            Chord(vec!["ctrl".into(), "v".into()]),
        ] {
            assert!(
                matches!(
                    run(&mut h, action),
                    Err(Miss::OffLimits(OffLimits::Terminal))
                ),
                "{terminal}"
            );
        }
        // Ctrl can start a window-manager shortcut. The V must never reach the terminal.
        let mut keys = vec![];
        for event in events(&c)? {
            match event {
                Event::ButtonPress(_) => panic!("click reached {terminal}"),
                Event::KeyPress(k) => keys.push((k.detail, true)),
                Event::KeyRelease(k) => keys.push((k.detail, false)),
                _ => (),
            }
        }
        assert_eq!(keys, [(37, true), (37, false)], "{terminal}");
        run(&mut h, Move([At(420.), Stay]))?;
        let scroll = Scroll {
            at: HERE,
            right: 0,
            down: 1,
        };
        assert!(
            matches!(
                run(&mut h, scroll),
                Err(Miss::OffLimits(OffLimits::Terminal))
            ),
            "{terminal}"
        );
        assert!(
            !events(&c)?
                .iter()
                .any(|e| matches!(e, Event::ButtonPress(_))),
            "scroll reached {terminal}"
        );
    }
    class("OtherApp")?;
    let terminal = c.generate_id()?;
    c.create_window(
        0,
        terminal,
        root,
        20,
        20,
        100,
        100,
        0,
        WindowClass::INPUT_OUTPUT,
        0,
        &CreateWindowAux::new().override_redirect(1).event_mask(mask),
    )?
    .check()?;
    c.change_property(
        PropMode::REPLACE,
        terminal,
        AtomEnum::WM_CLASS,
        AtomEnum::STRING,
        8,
        6,
        b"XTerm\0",
    )?
    .check()?;
    c.map_window(terminal)?.check()?;
    events(&c)?;
    thread::scope(|scope| -> Result<()> {
        let typing = scope.spawn(|| run(&mut h, Type("a".repeat(10000))));
        let start = Instant::now();
        loop {
            if matches!(c.poll_for_event()?, Some(Event::KeyPress(_))) {
                break;
            }
            assert!(start.elapsed() < Duration::from_secs(2));
            thread::yield_now();
        }
        c.set_input_focus(InputFocus::PARENT, terminal, 0u32)?
            .check()?;
        assert!(matches!(
            typing.join().expect("typing thread"),
            Err(Miss::OffLimits(OffLimits::Terminal))
        ));
        Ok(())
    })?;
    assert!(
        !events(&c)?
            .iter()
            .any(|e| matches!(e,Event::KeyPress(k) if k.event==terminal))
    );
    assert!(matches!(
        run(&mut h, Press("enter".into())),
        Err(Miss::OffLimits(OffLimits::Terminal))
    ));
    c.set_input_focus(InputFocus::PARENT, window, 0u32)?
        .check()?;
    assert!(matches!(
        run(
            &mut h,
            Drag {
                from: HERE,
                to: Some([At(70.), At(70.)]),
                button: Left
            }
        ),
        Err(Miss::OffLimits(OffLimits::Terminal))
    ));
    assert!(
        !events(&c)?
            .iter()
            .any(|e| matches!(e, Event::ButtonPress(_)))
    );
    c.destroy_window(terminal)?.check()?;
    eprintln!("focus switched mid-type without terminal key delivery");

    run(&mut h, click)?;
    run(&mut h, Press("escape".into()))?;
    assert!(real.poll()?.is_empty());
    assert_eq!(h.person(), Person::default());
    eprintln!(
        "settings and other apps allowed, private controls and four terminal classes blocked"
    );
    run(&mut h, Press("caps_lock".into()))?;
    events(&c)?;
    let typed = Instant::now();
    run(&mut h, Type("aAéЖ🌍\r\n\t".into()))?;
    thread::sleep(Duration::from_millis(120));
    let mut symbols = vec![];
    let mut borrowed = None;
    for e in events(&c)? {
        if let Event::KeyPress(k) = e {
            assert!(!k.state.contains(KeyButMask::LOCK));
            let row = c.get_keyboard_mapping(k.detail, 1)?.reply()?;
            let sym = row.keysyms[0];
            if sym == Keysym::from_char('🌍').raw() {
                borrowed = Some(k.detail)
            }
            symbols.push(sym);
        }
    }
    eprintln!("delayed client received {} key presses", symbols.len());
    assert!(
        symbols
            == "aAéЖ🌍"
                .chars()
                .map(|ch| Keysym::from_char(ch).raw())
                .chain([0xff0d, 0xff09])
                .collect::<Vec<_>>()
    );
    assert!(
        c.query_pointer(root)?
            .reply()?
            .mask
            .contains(KeyButMask::LOCK)
    );
    run(&mut h, Press("caps_lock".into()))?;

    let grab = c
        .grab_pointer(
            false,
            window,
            EventMask::POINTER_MOTION,
            GrabMode::ASYNC,
            GrabMode::ASYNC,
            window,
            0u32,
            0u32,
        )?
        .reply()?;
    assert_eq!(grab.status, GrabStatus::SUCCESS);
    let mut total = 0;
    for _ in 0..12 {
        c.warp_pointer(0u32, window, 0, 0, 0, 0, 400, 300)?
            .check()?;
        events(&c)?;
        run(&mut h, Move([By(100.), Stay]))?;
        let log = events(&c)?;
        let Some(Event::MotionNotify(m)) = log.iter().find(|e| matches!(e, Event::MotionNotify(_)))
        else {
            anyhow::bail!("No grabbed motion")
        };
        total += m.root_x - 400;
    }
    eprintln!("grabbed and recentered over {total} px");
    assert_eq!(total, 1200);
    xi::xi_query_version(&c, 2, 1)?.reply()?;
    xi::xi_select_events(
        &c,
        root,
        &[xi::EventMask {
            deviceid: 1,
            mask: vec![xi::XIEventMask::RAW_MOTION],
        }],
    )?
    .check()?;
    run(&mut h, Move([By(1000.), Stay]))?;
    let raw: Vec<_> = events(&c)?
        .into_iter()
        .filter_map(|e| match e {
            Event::XinputRawMotion(m) => m.axisvalues_raw.first().map(|x| x.integral),
            _ => None,
        })
        .collect();
    eprintln!("raw delta beyond screen edge {raw:?}");
    assert!(raw.contains(&1000));
    c.ungrab_pointer(0u32)?.check()?;
    assert_eq!(h.person(), Person::default());
    xi::xi_query_version(&c, 2, 1)?.reply()?;
    let master = xi::xi_query_device(&c, 0u16)?
        .reply()?
        .infos
        .into_iter()
        .find(|d| d.name == b"Virtual core pointer")
        .expect("core pointer");
    let other = xi::xi_query_device(&c, 0u16)?
        .reply()?
        .infos
        .into_iter()
        .find(|d| d.name == b"Other pointer")
        .expect("test master");
    xi::xi_set_client_pointer(&c, 0, other.deviceid)?.check()?;
    xtest::get_version(&c, 2, 2)?.reply()?;
    xtest::fake_input(&c, MOTION_NOTIFY_EVENT, 1, 0, root, 15, 0, 0)?.check()?;
    assert_eq!(h.person(), Person::default());
    xtest::fake_input(&c, MOTION_NOTIFY_EVENT, 1, 0, root, 15, 0, 0)?.check()?;
    thread::sleep(Duration::from_millis(430));
    assert_eq!(h.person(), Person::default());

    xi::xi_set_client_pointer(&c, 0, master.deviceid)?.check()?;
    for action in [
        Move([At(10.), Stay]),
        Drag {
            from: HERE,
            to: Some([At(40.), Stay]),
            button: Left,
        },
        Type("x".repeat(10000)),
    ] {
        go.store(true, Ordering::Release);
        run(&mut h, Hold(Held::Key("shift".into())))?;
        let stopped = thread::scope(|s| {
            let stop = s.spawn(|| {
                thread::sleep(Duration::from_millis(15));
                go.store(false, Ordering::Release);
                Instant::now()
            });
            assert!(matches!(
                h.run(&action, &layout, Pace::Easy, &go),
                Err(Miss::Stopped)
            ));
            stop.join().expect("stop thread")
        });
        eprintln!("stopped in {:?}", stopped.elapsed());
        assert!(stopped.elapsed() < Duration::from_millis(30));
        assert!(h.held().is_empty());
        assert!(
            !c.query_pointer(root)?
                .reply()?
                .mask
                .intersects(KeyButMask::SHIFT | KeyButMask::BUTTON1)
        );
    }
    go.store(true, Ordering::Release);
    run(&mut h, Shortcut("space_right".into()))?;
    thread::sleep(Duration::from_millis(100));
    let atom = c.intern_atom(false, b"_NET_CURRENT_DESKTOP")?.reply()?.atom;
    assert_eq!(
        c.get_property(false, root, atom, AtomEnum::CARDINAL, 0, 1)?
            .reply()?
            .value32()
            .and_then(|mut v| v.next()),
        Some(1)
    );
    run(&mut h, Shortcut("space_left".into()))?;
    assert!(matches!(
        run(&mut h, Shortcut("spotlight".into())),
        Err(Miss::Failed(_))
    ));
    // xfwm4 does not advertise a launcher. Stand in for a panel that does.
    use x11rb::wrapper::ConnectionExt as _;
    let panel = c.intern_atom(false, b"_GNOME_PANEL_ACTION")?.reply()?.atom;
    let dialog = c
        .intern_atom(false, b"_GNOME_PANEL_ACTION_RUN_DIALOG")?
        .reply()?
        .atom;
    let supported = c.intern_atom(false, b"_NET_SUPPORTED")?.reply()?.atom;
    c.change_window_attributes(
        root,
        &ChangeWindowAttributesAux::new().event_mask(EventMask::SUBSTRUCTURE_NOTIFY),
    )?
    .check()?;
    c.change_property32(PropMode::APPEND, root, supported, AtomEnum::ATOM, &[panel])?
        .check()?;
    run(&mut h, Shortcut("spotlight_window".into()))?;
    assert!(events(&c)?.iter().any(
        |e| matches!(e,Event::ClientMessage(m) if m.type_==panel && m.data.as_data32()[0]==dialog)
    ));
    drop(h);
    let (killer, _) = x11rb::connect(None)?;
    xtest::get_version(&killer, 2, 2)?.reply()?;
    xtest::fake_input(&killer, KEY_PRESS_EVENT, 37, 0, root, 0, 0, 0)?.check()?;
    xtest::fake_input(&killer, BUTTON_PRESS_EVENT, 1, 0, root, 0, 0, 0)?.check()?;
    drop(killer);
    assert!(
        c.query_pointer(root)?
            .reply()?
            .mask
            .contains(KeyButMask::CONTROL | KeyButMask::BUTTON1)
    );
    let _restarted = Hands::open(privacy)?;
    assert!(
        !c.query_pointer(root)?
            .reply()?
            .mask
            .intersects(KeyButMask::CONTROL | KeyButMask::BUTTON1)
    );
    thread::sleep(Duration::from_millis(2700).saturating_sub(typed.elapsed()));
    assert_eq!(
        c.get_keyboard_mapping(borrowed.expect("emoji key"), 1)?
            .reply()?
            .keysyms[0],
        Keysym::from_char('🌍').raw()
    );
    thread::sleep(Duration::from_millis(500));
    assert!(
        c.get_keyboard_mapping(borrowed.expect("emoji key"), 1)?
            .reply()?
            .keysyms
            .iter()
            .all(|s| *s == 0)
    );
    Ok(())
}

#[test]
#[ignore = "private nested Xephyr inside Xvfb"]
fn real_source() -> Result<()> {
    let outer = std::env::var("HANDS_OUTER")?;
    let inner = std::env::var("DISPLAY")?;
    assert_ne!(outer, inner);
    assert_eq!(std::env::var("HANDS_PRIVATE_X")?, inner);
    for display in [&outer, &inner] {
        assert!(display.trim_start_matches(':').parse::<u32>()? > 0);
    }
    let (host, n) = x11rb::connect(Some(&outer))?;
    let root = host.setup().roots[n].root;
    let xephyr = host
        .query_tree(root)?
        .reply()?
        .children
        .into_iter()
        .find(|w| {
            host.get_window_attributes(*w)
                .ok()
                .and_then(|r| r.reply().ok())
                .is_some_and(|a| a.map_state == MapState::VIEWABLE)
        })
        .expect("nested display");
    host.set_input_focus(InputFocus::PARENT, xephyr, 0u32)?
        .check()?;
    xtest::get_version(&host, 2, 2)?.reply()?;
    let mut h = Hands::open(Arc::new(Privacy::default()))?;
    let mut real = RealKeys::open(&[9])?;
    xtest::fake_input(&host, MOTION_NOTIFY_EVENT, 0, 0, root, 110, 115, 0)?.check()?;
    for (down, code) in [
        (BUTTON_PRESS_EVENT, 1),
        (KEY_PRESS_EVENT, 9),
        (KEY_PRESS_EVENT, 36),
    ] {
        xtest::fake_input(&host, down, code, 0, root, 0, 0, 0)?.check()?;
        xtest::fake_input(&host, down + 1, code, 0, root, 0, 0, 0)?.check()?;
    }
    thread::sleep(Duration::from_millis(120));
    let person = h.person();
    eprintln!(
        "nested source movement {:?}, action {:?}",
        person.moved.map(|t| t.elapsed()),
        person.acted.map(|t| t.elapsed())
    );
    assert!(
        person
            .moved
            .is_some_and(|t| t.elapsed() >= Duration::from_millis(50))
    );
    assert!(person.acted.is_some());
    assert_eq!(real.poll()?, [9]);
    assert_eq!(h.person(), person);
    for event in [BUTTON_PRESS_EVENT, BUTTON_RELEASE_EVENT] {
        xtest::fake_input(&host, event, 1, 0, root, 0, 0, 0)?.check()?;
    }
    thread::sleep(Duration::from_millis(50));
    assert!(h.person().acted > person.acted);
    assert!(real.poll()?.is_empty());
    let (inner, n) = x11rb::connect(None)?;
    let screen = inner.setup().roots[n].root;
    let layout = small_layout();
    let go = AtomicBool::new(true);
    let (tx, rx) = std::sync::mpsc::channel();
    h.on_pointer(move |event| {
        if let othersky_core::Event::Borrowed(yes) = event {
            let _ = tx.send(yes);
        }
    });
    let target = Move([At(220.), At(230.)]);
    h.run(&Hold(Held::Key("ctrl".into())), &layout, Pace::Fastest, &go)?;
    assert!(
        inner
            .query_pointer(screen)?
            .reply()?
            .mask
            .contains(KeyButMask::CONTROL)
    );
    xtest::fake_input(&host, MOTION_NOTIFY_EVENT, 0, 0, root, 120, 125, 0)?.check()?;
    let before = person.moved;
    let deadline = Instant::now() + Duration::from_secs(1);
    while h.person().moved == before {
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(2));
    }
    assert!(
        !inner
            .query_pointer(screen)?
            .reply()?
            .mask
            .contains(KeyButMask::CONTROL)
    );
    h.run(&target, &layout, Pace::Fastest, &go)?;
    assert!(rx.try_recv()?);
    for event in [BUTTON_PRESS_EVENT, BUTTON_RELEASE_EVENT] {
        xtest::fake_input(&host, event, 1, 0, root, 0, 0, 0)?.check()?;
    }
    let start = Instant::now();
    loop {
        h.person();
        if let Ok(borrowed) = rx.try_recv() {
            assert!(!borrowed);
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(1));
        thread::sleep(Duration::from_millis(2));
    }
    let at = inner.query_pointer(screen)?.reply()?;
    assert_eq!((at.root_x, at.root_y), (220, 230));
    h.run(&target, &layout, Pace::Fastest, &go)?;
    assert!(rx.try_recv()?);
    thread::scope(|scope| -> Result<()> {
        let drag = scope.spawn(|| {
            h.run(
                &Drag {
                    from: HERE,
                    to: Some([At(450.), At(310.)]),
                    button: Left,
                },
                &layout,
                Pace::Easy,
                &go,
            )
        });
        let start = Instant::now();
        while !inner
            .query_pointer(screen)?
            .reply()?
            .mask
            .contains(KeyButMask::BUTTON1)
        {
            assert!(start.elapsed() < Duration::from_secs(1));
            thread::sleep(Duration::from_millis(2));
        }
        xtest::fake_input(&host, MOTION_NOTIFY_EVENT, 0, 0, root, 150, 165, 0)?.check()?;
        assert!(drag.join().expect("drag thread").is_err());
        Ok(())
    })?;
    assert!(!rx.try_recv()?);
    let at = inner.query_pointer(screen)?.reply()?;
    assert!(!at.mask.contains(KeyButMask::BUTTON1));
    assert_eq!((at.root_x, at.root_y), (150, 165));
    h.let_go();
    let after = inner.query_pointer(screen)?.reply()?;
    assert_eq!((after.root_x, after.root_y), (150, 165));
    Ok(())
}

fn small_layout() -> Layout {
    Layout {
        epoch: 1,
        size: [640, 480],
        screen: Screen {
            id: "test".into(),
            name: String::new(),
            desktop: [0, 0, 640, 480],
        },
    }
}

// GetCursorImage reports the selected sprite even while it is hidden. Read Xvfb's
// actual scanout on an otherwise solid black screen instead.
fn visible(expected: bool) -> Result<()> {
    let path = std::path::PathBuf::from(std::env::var("HOME")?).join("Xvfb_screen0");
    let start = Instant::now();
    loop {
        let frame = std::fs::read(&path)?;
        if frame[frame.len() - 640 * 480 * 4..].iter().any(|v| *v != 0) == expected {
            return Ok(());
        }
        anyhow::ensure!(
            start.elapsed() < Duration::from_secs(2),
            "expected cursor visible={expected}"
        );
        thread::sleep(Duration::from_millis(5));
    }
}

#[test]
#[ignore = "private Xvfb with a readable framebuffer"]
fn borrowed_cursor() -> Result<()> {
    use othersky_core::Event as Notice;
    use std::os::unix::process::ExitStatusExt;
    assert_eq!(std::env::var("HANDS_PRIVATE_X")?, std::env::var("DISPLAY")?);
    assert!(
        std::env::var("DISPLAY")?
            .trim_start_matches(':')
            .parse::<u32>()?
            > 0
    );
    let (c, n) = x11rb::connect(None)?;
    let root = c.setup().roots[n].root;
    let layout = small_layout();
    let go = AtomicBool::new(true);
    let run = |h: &mut Hands, a| h.run(&a, &layout, Pace::Fastest, &go);
    let position = || -> Result<_> {
        let p = c.query_pointer(root)?.reply()?;
        Ok((p.root_x, p.root_y))
    };
    let privacy = Arc::new(Privacy::default());
    let mut h = Hands::open(privacy.clone())?;
    let target = Move([At(200.), At(220.)]);
    if std::env::var_os("HANDS_KILL_CHILD").is_some() {
        run(&mut h, target)?;
        thread::sleep(Duration::from_secs(5));
        anyhow::bail!("child was not killed")
    }
    c.warp_pointer(0u32, root, 0, 0, 0, 0, 100, 130)?.check()?;
    visible(true)?;
    let (tx, rx) = std::sync::mpsc::channel();
    h.on_pointer(move |event| {
        let _ = tx.send(event);
    });
    run(&mut h, target.clone())?;
    assert_eq!(rx.try_recv()?, Notice::Borrowed(true));
    assert_eq!(
        rx.try_iter().last(),
        Some(Notice::Pointer {
            to: [200., 220.],
            ms: 0
        })
    );
    visible(false)?;
    assert_eq!(position()?, (200, 220));
    thread::sleep(Duration::from_millis(2020));
    h.person();
    assert!(rx.try_recv().is_err());
    assert_eq!(position()?, (200, 220));
    visible(false)?;
    run(&mut h, Hold(Held::Button(Left, HERE)))?;
    h.let_go();
    assert!(
        !c.query_pointer(root)?
            .reply()?
            .mask
            .contains(KeyButMask::BUTTON1)
    );
    assert_eq!(position()?, (200, 220));
    visible(false)?;

    let click = Click {
        at: HERE,
        button: Left,
        times: 1,
    };
    run(&mut h, click.clone())?;
    assert_eq!(position()?, (200, 220));
    privacy.private.store(true, Ordering::Relaxed);
    assert!(matches!(
        run(&mut h, click.clone()),
        Err(Miss::OffLimits(_))
    ));
    privacy.private.store(false, Ordering::Relaxed);
    visible(false)?;
    assert_eq!(position()?, (200, 220));
    c.change_window_attributes(
        root,
        &ChangeWindowAttributesAux::new().event_mask(
            EventMask::BUTTON_PRESS | EventMask::BUTTON_RELEASE | EventMask::POINTER_MOTION,
        ),
    )?
    .check()?;
    for action in [
        click,
        Drag {
            from: HERE,
            to: None,
            button: Left,
        },
    ] {
        run(&mut h, target.clone())?;
        c.warp_pointer(0u32, root, 0, 0, 0, 0, 310, 340)?.check()?;
        assert!(run(&mut h, action).is_err());
        assert_eq!(position()?, (310, 340));
        assert!(
            !events(&c)?
                .iter()
                .any(|e| matches!(e, Event::ButtonPress(_)))
        );
        visible(true)?;
    }
    run(&mut h, Hold(Held::Button(Left, [At(40.), At(60.)])))?;
    c.warp_pointer(0u32, root, 0, 0, 0, 0, 310, 340)?.check()?;
    assert!(run(&mut h, Release(None)).is_err());
    assert!(
        !c.query_pointer(root)?
            .reply()?
            .mask
            .contains(KeyButMask::BUTTON1)
    );
    assert_eq!(position()?, (310, 340));
    visible(true)?;

    x11rb::protocol::xfixes::query_version(&c, 4, 0)?.reply()?;
    x11rb::protocol::xfixes::hide_cursor(&c, root)?.check()?;
    run(&mut h, target.clone())?;
    drop(h);
    visible(false)?;
    x11rb::protocol::xfixes::show_cursor(&c, root)?.check()?;
    visible(true)?;
    assert_eq!(position()?, (200, 220));
    c.warp_pointer(0u32, root, 0, 0, 0, 0, 310, 340)?.check()?;
    let mut h = Hands::open(privacy)?;
    let window = c.generate_id()?;
    let font = c.generate_id()?;
    let cursor = c.generate_id()?;
    c.open_font(font, b"cursor")?.check()?;
    c.create_glyph_cursor(cursor, font, font, 152, 153, 0, 0, 0, 65535, 65535, 65535)?
        .check()?;
    c.create_window(
        0,
        window,
        root,
        180,
        200,
        60,
        60,
        0,
        WindowClass::INPUT_OUTPUT,
        0,
        &CreateWindowAux::new().cursor(cursor).event_mask(
            EventMask::ENTER_WINDOW
                | EventMask::BUTTON_PRESS
                | EventMask::BUTTON_RELEASE
                | EventMask::BUTTON_MOTION,
        ),
    )?
    .check()?;
    c.map_window(window)?.check()?;
    let sprite = || -> Result<_> {
        Ok(x11rb::protocol::xfixes::get_cursor_image(&c)?
            .reply()?
            .cursor_serial)
    };
    let arrow = sprite()?;
    events(&c)?;
    run(&mut h, target.clone())?;
    assert!(
        events(&c)?
            .iter()
            .any(|e| matches!(e,Event::EnterNotify(m) if m.event==window))
    );
    assert_ne!(sprite()?, arrow);
    visible(false)?;
    run(
        &mut h,
        Drag {
            from: HERE,
            to: Some([At(235.), At(245.)]),
            button: Left,
        },
    )?;
    let log = events(&c)?;
    assert!(log.iter().any(|e|matches!(e,Event::MotionNotify(m) if m.event==window && m.state.contains(KeyButMask::BUTTON1))));
    assert!(
        log.iter()
            .any(|e| matches!(e,Event::ButtonRelease(m) if m.event==window))
    );
    visible(false)?;
    h.let_go();
    visible(false)?;
    c.destroy_window(window)?.check()?;
    run(&mut h, target)?;
    drop(h);
    visible(true)?;
    assert_eq!(position()?, (200, 220));

    c.warp_pointer(0u32, root, 0, 0, 0, 0, 310, 340)?.check()?;
    let mut child = std::process::Command::new(std::env::current_exe()?)
        .args(["--ignored", "--exact", "borrowed_cursor"])
        .env("HANDS_KILL_CHILD", "1")
        .spawn()?;
    visible(false)?;
    child.kill()?;
    assert_eq!(child.wait()?.signal(), Some(9));
    visible(true)?;
    assert_eq!(position()?, (200, 220));
    Ok(())
}
