//! X11, through XTEST. The server says which device each input came from, and stops every other
//! client while we check and send.
mod devices;
mod input;
mod keys;
mod limits;
mod mapping;
mod shortcuts;

use crate::{
    Backend, Person,
    borrow::Owner,
    check, denied,
    launcher::launcher,
    rules::{Desk, Gate, Input, Rules, Step, Typing},
    trail::{Reports, Trail},
    wait,
};
use anyhow::{Result, bail, ensure};
pub use devices::{physical_button, release_leftovers};
pub use input::RealKeys;
use othersky_core::{Abilities, Axis, Button, Layout, Limits, OffLimits, Spot};
use othersky_windows::Terminals;
use std::{
    sync::{Arc, atomic::AtomicBool},
    thread,
    time::{Duration, Instant},
};
use x11rb::{
    connection::Connection,
    protocol::{xfixes, xkb, xproto::*, xtest},
    rust_connection::RustConnection,
};

pub(super) struct X11 {
    conn: Arc<RustConnection>,
    root: Window,
    mouse: u8,
    terminals: Terminals,
    monitor: input::Monitor,
    mapping: mapping::Mapping,
    epoch: u64,
}

pub(super) fn open(limits: Arc<dyn Limits>) -> Result<Rules<X11>> {
    let (conn, screen) = x11rb::connect(None)?;
    let conn = Arc::new(conn);
    let root = conn.setup().roots[screen].root;
    xtest::get_version(&*conn, 2, 2)?.reply()?;
    ensure!(
        xkb::use_extension(&*conn, 1, 0)?.reply()?.supported,
        "XKB unavailable"
    );
    ensure!(
        xfixes::query_version(&*conn, 4, 0)?.reply()?.major_version >= 4,
        "XFixes 4 unavailable"
    );
    let mouse = devices::reset(&conn, root)?;
    let monitor = input::Monitor::open(&conn, root)?;
    let mapping = mapping::Mapping::new(conn.clone())?;
    let desk = X11 {
        conn,
        root,
        mouse,
        terminals: Terminals::installed(),
        monitor,
        mapping,
        epoch: 0,
    };
    Ok(Rules::new(
        desk,
        limits,
        Trail::new(Reports::Device, None),
        None,
    ))
}

/// No other client can move the mouse, a window or the focus until this is done.
fn locked(
    hands: &mut Rules<X11>,
    deliver: impl FnOnce(&mut Rules<X11>) -> Result<()>,
) -> Result<()> {
    hands.desk.conn.grab_server()?.check()?;
    let result = deliver(hands);
    hands.desk.conn.ungrab_server()?.check()?;
    result
}

impl Desk for X11 {
    const PASSES_PRIVATE: bool = true;

    fn abilities(&self) -> Abilities {
        Abilities::X11
    }

    fn look(hands: &mut Rules<Self>) -> Result<Option<[f32; 2]>> {
        let X11 { monitor, conn, .. } = &mut hands.desk;
        let moved = monitor.update(conn).unwrap_or(true);
        let person = monitor.person();
        // Keep a newer move that only the place gave away.
        hands.person.moved = hands.person.moved.max(person.moved);
        hands.person.acted = person.acted;
        if moved {
            hands.own(Owner::Person)?;
            bail!("Mouse taken")
        }
        hands.desk.position().map(Some)
    }

    fn ready(hands: &mut Rules<Self>, spot: Option<Spot>, layout: &Layout) -> Result<()> {
        // RandR may move the pointer with its monitor. Its old root coordinates no longer
        // describe the intended location. Only a fresh absolute target can start a new path.
        if hands.desk.epoch != layout.epoch
            && !hands.dragging()
            && matches!(spot, Some([Axis::At(_), Axis::At(_)]))
        {
            hands.own(Owner::Person)?;
            hands.desk.epoch = layout.epoch;
        }
        Ok(())
    }

    fn terminal(&mut self, _: &dyn Limits, point: Option<[i32; 2]>) -> Result<()> {
        match point {
            Some(at) => self.check_windows(self.root, Some(at)),
            None => self.check_focus(self.focus()?),
        }
    }

    /// X says whose click it was, so the app isn't told where Skydive pressed. It could only take
    /// the person's stop there for Skydive's.
    fn guarded(
        hands: &mut Rules<Self>,
        gate: Gate,
        go: &AtomicBool,
        send: impl FnOnce(&mut Rules<Self>) -> Result<()>,
    ) -> Result<()> {
        check(go)?;
        let focus = if let Gate::Key { down, .. } = gate {
            // Letting go of a key never depends on the mouse. If it failed, the key-up would go to
            // our own grab, and apps take that for a lost focus.
            if down {
                hands.look()?;
            }
            Some(hands.desk.focus()?)
        } else {
            None
        };
        // The app may need its own X connection to answer. Only grab the server
        // after asking, then recheck the target before delivery.
        hands.private(gate)?;
        locked(hands, |hands| {
            hands.terminal(gate)?;
            if let Some(focus) = focus {
                ensure!(hands.desk.focus()? == focus, "Focus changed");
            } else {
                hands.look()?;
            }
            if let Gate::Press(at) | Gate::Notch(at) | Gate::Step(Step { from: Some(at), .. }) =
                gate
            {
                Self::arrived(hands, at)?;
            }
            check(go)?;
            send(hands)
        })
    }

    fn arrived(hands: &mut Rules<Self>, at: [f32; 2]) -> Result<()> {
        if hands.trail.seen != Some(at) {
            hands.person.moved = Some(Instant::now());
            hands.own(Owner::Person)?;
            bail!("Pointer moved")
        }
        Ok(())
    }

    fn send(&mut self, input: Input, down: bool, _: &[Input]) -> Result<()> {
        match input {
            Input::Key(code) if down => self.fake(KEY_PRESS_EVENT, code),
            Input::Key(code) => self.fake(KEY_RELEASE_EVENT, code),
            Input::Button(button) => self.button(
                match button {
                    Button::Left => 1,
                    Button::Middle => 2,
                    Button::Right => 3,
                },
                down,
            ),
            Input::Symbol(_) => bail!("X11 types by key"),
        }
    }

    fn step(&mut self, step: &Step, _: &Layout) -> Result<()> {
        let at = step.by.unwrap_or(step.to);
        ensure!(
            at.iter().all(|v| (-32768.0..=32767.0).contains(v)),
            "Motion out of range"
        );
        xtest::fake_input(
            &*self.conn,
            MOTION_NOTIFY_EVENT,
            step.by.is_some().into(),
            0,
            self.root,
            at[0] as i16,
            at[1] as i16,
            0,
        )?
        .check()?;
        Ok(())
    }

    fn scroll(&mut self, horizontal: bool, notches: i32) -> Result<()> {
        let code = match (horizontal, notches < 0) {
            (false, true) => 4,
            (false, false) => 5,
            (true, true) => 6,
            (true, false) => 7,
        };
        self.button(code, true)?;
        self.button(code, false)
    }

    fn free(hands: &mut Rules<Self>, input: Input) {
        let gate = match input {
            Input::Button(_) => hands.cursor.aim().map(Gate::Press),
            _ => Some(Gate::Key {
                roaming: hands.roaming(input),
                down: false,
            }),
        };
        // This is not Skydive's work, so its stop doesn't count.
        let go = AtomicBool::new(true);
        let send = |hands: &mut Rules<Self>| hands.desk.send(input, false, &[]);
        if !gate.is_some_and(|gate| Self::guarded(hands, gate, &go, send).is_ok()) {
            let _ = locked(hands, |hands| hands.desk.cancel_input(input));
        }
    }

    fn edges(&self) -> Result<Option<[f32; 2]>> {
        let root = self.conn.get_geometry(self.root)?.reply()?;
        Ok(Some([root.width.into(), root.height.into()]))
    }

    fn borrow(&self, ours: bool) -> Result<()> {
        if ours {
            xfixes::hide_cursor(&*self.conn, self.root)?.check()?;
        } else {
            xfixes::show_cursor(&*self.conn, self.root)?.check()?;
        }
        Ok(())
    }
}

impl X11 {
    fn position(&self) -> Result<[f32; 2]> {
        let p = self.conn.query_pointer(self.root)?.reply()?;
        Ok([p.root_x.into(), p.root_y.into()])
    }

    fn focus(&self) -> Result<Window> {
        Ok(self.conn.get_input_focus()?.reply()?.focus)
    }

    fn fake(&self, event: u8, code: u8) -> Result<()> {
        xtest::fake_input(&*self.conn, event, code, 0, self.root, 0, 0, 0)?.check()?;
        Ok(())
    }

    fn button(&self, code: u8, down: bool) -> Result<()> {
        let event = if down {
            BUTTON_PRESS_EVENT
        } else {
            BUTTON_RELEASE_EVENT
        };
        let code = devices::physical_button(&self.conn, self.mouse.into(), code)?;
        self.fake(event, code)
    }

    // Send a mandatory key-up to our own grab if focus changed to a private widget.
    // Never leave XTEST down, even if another client already holds the grab.
    fn cancel_input(&mut self, input: Input) -> Result<()> {
        let keyboard = matches!(input, Input::Key(_));
        let grabbed = if keyboard {
            self.conn
                .grab_keyboard(false, self.root, 0u32, GrabMode::ASYNC, GrabMode::ASYNC)?
                .reply()?
                .status
        } else {
            self.conn
                .grab_pointer(
                    false,
                    self.root,
                    EventMask::BUTTON_RELEASE,
                    GrabMode::ASYNC,
                    GrabMode::ASYNC,
                    0u32,
                    0u32,
                    0u32,
                )?
                .reply()?
                .status
        } == GrabStatus::SUCCESS;
        let result = self.send(input, false, &[]);
        if grabbed {
            if keyboard {
                self.conn.ungrab_keyboard(0u32)?.check()?
            } else {
                self.conn.ungrab_pointer(0u32)?.check()?
            }
        }
        result
    }
}
