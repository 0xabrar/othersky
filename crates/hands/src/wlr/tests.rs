//! Drive the real client over a private socket. No compositor, input devices or session bus.
use super::*;
use crate::Miss;
use othersky_core::{Action, Axis, Held, OffLimits, Pace, Screen};
use std::{os::unix::net::UnixStream, sync::atomic::Ordering, thread, time::Duration};
use wayland_protocols_misc::zwp_virtual_keyboard_v1::server::{
    zwp_virtual_keyboard_manager_v1 as km, zwp_virtual_keyboard_v1 as k,
};
use wayland_protocols_wlr::virtual_pointer::v1::server::{
    zwlr_virtual_pointer_manager_v1 as pm, zwlr_virtual_pointer_v1 as p,
};
use wayland_server::{
    Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource, WEnum,
    protocol::{
        wl_output::{Mode, Subpixel, Transform, WlOutput},
        wl_seat::WlSeat,
    },
};

#[derive(Default)]
struct Server(Vec<&'static str>);
macro_rules! global {
    ($ty:ty,$object:ident,$body:block) => {
        impl GlobalDispatch<$ty, ()> for Server {
            fn bind(
                _: &mut Self,
                _: &DisplayHandle,
                _: &Client,
                id: New<$ty>,
                _: &(),
                init: &mut DataInit<'_, Self>,
            ) {
                let $object = init.init(id, ());
                $body
            }
        }
    };
}
macro_rules! requests {
    ($ty:ty,$state:ident,$request:ident,$init:ident,$body:block)=>{
        impl Dispatch<$ty,()> for Server{
            fn request($state:&mut Self,_:&Client,_:&$ty,$request:<$ty as Resource>::Request,_:&(),_:&DisplayHandle,$init:&mut DataInit<'_,Self>)$body
        }
    }
}
/// The name of an output and its left edge.
type Place = (&'static str, i32);
impl GlobalDispatch<WlOutput, Place> for Server {
    fn bind(
        _: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        id: New<WlOutput>,
        &(name, left): &Place,
        init: &mut DataInit<'_, Self>,
    ) {
        let o = init.init(id, name);
        let blank = String::new;
        o.geometry(
            left,
            0,
            0,
            0,
            Subpixel::Unknown,
            blank(),
            blank(),
            Transform::Normal,
        );
        o.mode(Mode::Current, 800, 600, 60000);
        o.name(name.into());
        o.done();
    }
}
impl Dispatch<WlOutput, &'static str> for Server {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &WlOutput,
        _: <WlOutput as Resource>::Request,
        _: &&'static str,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }
}
global!(WlSeat, _seat, {});
global!(pm::ZwlrVirtualPointerManagerV1, _manager, {});
global!(km::ZwpVirtualKeyboardManagerV1, _manager, {});
requests!(WlSeat, _s, _r, _init, {});
requests!(pm::ZwlrVirtualPointerManagerV1, s, r, init, {
    match r {
        pm::Request::CreateVirtualPointer { id, .. } => {
            init.init(id, ());
            s.0.push("pointer");
        }
        pm::Request::CreateVirtualPointerWithOutput { id, output, .. } => {
            init.init(id, ());
            s.0.push(*output.unwrap().data::<&'static str>().unwrap());
        }
        _ => {}
    }
});
requests!(km::ZwpVirtualKeyboardManagerV1, _s, r, init, {
    if let km::Request::CreateVirtualKeyboard { id, .. } = r {
        init.init(id, ());
    }
});
requests!(p::ZwlrVirtualPointerV1, s, r, _init, {
    match r {
        p::Request::MotionAbsolute { .. } => s.0.push("move"),
        p::Request::Motion { dx, dy, .. } => {
            assert_eq!([dx, dy], [10., -5.]);
            s.0.push("relative")
        }
        p::Request::AxisDiscrete {
            axis: WEnum::Value(axis),
            value,
            discrete,
            ..
        } => {
            assert_eq!(value, 15. * f64::from(discrete));
            match axis {
                wayland_server::protocol::wl_pointer::Axis::VerticalScroll if discrete == -1 => {
                    s.0.push("upward")
                }
                wayland_server::protocol::wl_pointer::Axis::HorizontalScroll if discrete == 1 => {
                    s.0.push("rightward")
                }
                _ => panic!("unexpected wheel direction"),
            }
        }
        p::Request::AxisSource { .. } => s.0.push("source"),
        p::Request::Button {
            state: WEnum::Value(wayland_server::protocol::wl_pointer::ButtonState::Pressed),
            ..
        } => s.0.push("down"),
        p::Request::Button { .. } => s.0.push("up"),
        p::Request::Frame => s.0.push("frame"),
        _ => {}
    }
});
requests!(k::ZwpVirtualKeyboardV1, s, r, _init, {
    match r {
        k::Request::Key { state: 1, .. } => s.0.push("press"),
        k::Request::Key { .. } => s.0.push("release"),
        k::Request::Keymap { .. } => s.0.push("map"),
        _ => {}
    }
});

#[derive(Default)]
struct Privacy(AtomicBool);
impl Limits for Privacy {
    fn private_at(&self, at: [i32; 2]) -> bool {
        at[0] >= 500
    }
    fn private_keys(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
}

/// The client, and what the compositor got from it once that is asked.
fn compositor(outputs: &[Place]) -> Result<(Display, impl FnOnce() -> Vec<&'static str>)> {
    let (client, server) = UnixStream::pair()?;
    let mut d = wayland_server::Display::<Server>::new()?;
    let mut handle = d.handle();
    for &place in outputs {
        handle.create_global::<Server, WlOutput, _>(4, place);
    }
    handle.create_global::<Server, WlSeat, _>(5, ());
    handle.create_global::<Server, pm::ZwlrVirtualPointerManagerV1, _>(2, ());
    handle.create_global::<Server, km::ZwpVirtualKeyboardManagerV1, _>(1, ());
    handle.insert_client(server, Arc::new(()))?;
    // Keep the compositor alive through the final round trip, including on a busy host.
    let (stop, running) = std::sync::mpsc::channel::<()>();
    let worker = thread::spawn(move || {
        let mut s = Server::default();
        while let Err(std::sync::mpsc::TryRecvError::Empty) = running.try_recv() {
            d.dispatch_clients(&mut s).unwrap();
            d.flush_clients().unwrap();
            thread::sleep(Duration::from_millis(1));
        }
        s.0
    });
    let display = Display::connect(othersky_wlr::wl::Connection::from_socket(client)?)?;
    Ok((display, move || {
        drop(stop);
        worker.join().unwrap()
    }))
}
fn screen((name, left): Place) -> Layout {
    Layout {
        epoch: 1,
        size: [800, 600],
        screen: Screen {
            id: name.into(),
            name: name.into(),
            desktop: [left, 0, 800, 600],
        },
    }
}

#[test]
fn niri_gets_one_pointer_and_only_on_the_shared_screen() -> Result<()> {
    let outputs = [("main", 0), ("shared", -800)];
    let (display, received) = compositor(&outputs)?;
    let mut h = connect(
        display,
        Quirks::of(Desktop::Niri),
        Arc::new(Privacy::default()),
        None,
        None,
        Terminals::default(),
    )?;
    assert!(h.abilities().input);
    for x in [90., 300.] {
        let click = Action::Click {
            at: [Axis::At(x), Axis::At(80.)],
            button: Button::Left,
            times: 1,
        };
        h.run(
            &click,
            &screen(outputs[1]),
            Pace::Fastest,
            &AtomicBool::new(true),
        )?;
        assert_eq!(h.here(), Some([x - 800., 80.]));
    }
    h.desk.display.sync()?;
    let click = ["move", "frame", "down", "frame", "up", "frame"];
    let expected = [&["map", "shared"][..], &click, &click].concat();
    assert_eq!(received(), expected);
    Ok(())
}

#[test]
fn click_drag_type_and_cleanup() -> Result<()> {
    let (display, received) = compositor(&[("test", 0)])?;
    let privacy = Arc::new(Privacy::default());
    let mut h = connect(
        display,
        Quirks::of(Desktop::Other),
        privacy.clone(),
        None,
        None,
        Terminals::default(),
    )?;
    let layout = screen(("test", 0));
    let go = AtomicBool::new(true);
    let at = |x| [Axis::At(x), Axis::At(80.)];
    let mut action = |a| h.run(&a, &layout, Pace::Fastest, &go);
    action(Action::Click {
        at: at(90.),
        button: Button::Left,
        times: 1,
    })?;
    action(Action::Drag {
        from: [Axis::Stay; 2],
        button: Button::Left,
        to: Some(at(210.)),
    })?;
    action(Action::Move([Axis::By(10.), Axis::By(-5.)]))?;
    action(Action::Scroll {
        at: [Axis::Stay; 2],
        right: 1,
        down: -2,
    })?;
    action(Action::Type("中".into()))?;
    action(Action::Hold(Held::Key("ctrl".into())))?;
    privacy.0.store(true, Ordering::Release);
    assert!(matches!(
        action(Action::Press("a".into())),
        Err(Miss::OffLimits(OffLimits::JustYou))
    ));
    assert!(matches!(
        action(Action::Click {
            at: at(510.),
            button: Button::Left,
            times: 1
        }),
        Err(Miss::OffLimits(OffLimits::JustYou))
    ));
    action(Action::Hold(Held::Button(Button::Left, [Axis::Stay; 2])))?;
    go.store(false, Ordering::Release);
    assert!(matches!(
        action(Action::Press("a".into())),
        Err(Miss::Stopped)
    ));
    h.desk.display.sync()?;
    let events = received();
    let mut expected = vec![
        "map", "pointer", "move", "frame", "down", "frame", "up", "frame", "down", "frame",
    ];
    let moves = events.iter().filter(|&&event| event == "move").count() - 1;
    assert!((1..=8).contains(&moves));
    for _ in 0..moves {
        expected.extend(["move", "frame"])
    }
    expected.extend([
        "up",
        "frame",
        "relative",
        "frame",
        "upward",
        "source",
        "frame",
        "upward",
        "source",
        "frame",
        "rightward",
        "source",
        "frame",
        "map",
        "press",
        "release",
        "press",
        "release",
        "down",
        "frame",
        "up",
        "frame",
    ]);
    assert_eq!(events, expected);
    Ok(())
}

#[test]
fn a_terminal_gets_modifiers_and_nothing_else() -> Result<()> {
    use othersky_windows::Target;
    struct Kitty;
    impl Windows for Kitty {
        fn focused(&mut self) -> Target {
            Target::App("kitty".into())
        }
        fn at(&mut self, _: [i32; 2]) -> Target {
            self.focused()
        }
    }
    let (display, received) = compositor(&[("test", 0)])?;
    let mut h = connect(
        display,
        Quirks::of(Desktop::Other),
        Arc::new(Privacy::default()),
        None,
        Some(Box::new(Kitty)),
        Terminals::installed(),
    )?;
    let layout = screen(("test", 0));
    let go = AtomicBool::new(true);
    let mut action = |a: &Action| h.run(a, &layout, Pace::Fastest, &go);
    let here = [Axis::Stay; 2];
    action(&Action::Move([Axis::At(90.), Axis::At(80.)]))?;
    action(&Action::Hold(Held::Key("alt".into())))?;
    action(&Action::Press("tab".into()))?;
    action(&Action::Release(None))?;
    for refused in [
        Action::Click {
            at: here,
            button: Button::Left,
            times: 1,
        },
        Action::Drag {
            from: here,
            to: Some([Axis::By(20.), Axis::Stay]),
            button: Button::Left,
        },
        Action::Scroll {
            at: here,
            right: 0,
            down: 1,
        },
        Action::Press("enter".into()),
        Action::Type("a".into()),
    ] {
        assert!(
            matches!(action(&refused), Err(Miss::OffLimits(OffLimits::Terminal))),
            "{refused:?}"
        );
    }
    assert!(matches!(
        action(&Action::Move([Axis::At(510.), Axis::Stay])),
        Err(Miss::OffLimits(OffLimits::JustYou))
    ));
    drop(h);
    assert_eq!(
        received(),
        [
            "map", "pointer", "move", "frame", "press", "press", "release", "release"
        ]
    );
    Ok(())
}
