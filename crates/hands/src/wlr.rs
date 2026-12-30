//! Sway, Hyprland, Niri and other compositors with a virtual pointer and keyboard.
mod keys;
mod mouse;
#[cfg(test)]
mod tests;
use crate::{
    Backend, Physical,
    borrow::Owner,
    check, check_target,
    launcher::launcher,
    rules::{Desk, Gate, Input, Rules, Step, Typing},
    trail::{Reports, Trail},
};
use anyhow::{Context, Result, bail, ensure};
use othersky_core::{Abilities, Button, Desktop, Layout, Limits, Spot};
use othersky_desktops::{Quirks, Shortcuts};
use othersky_windows::{Terminals, Windows};
use othersky_wlr::{
    Display, Keyboard, Monitor, Pointer,
    wl::{
        Proxy,
        protocol::wl_pointer::{Axis as Wheel, AxisSource, ButtonState},
    },
};
use std::{
    process::Command,
    sync::{Arc, atomic::AtomicBool},
};

pub(super) struct Wlr {
    display: Display,
    quirks: &'static Quirks,
    monitors: Vec<Monitor>,
    keyboard: Option<Keyboard>,
    /// Where it is bound to the shared screen, it comes with the first use of the mouse.
    pointer: Option<Pointer>,
    bound: bool,
    windows: Option<Box<dyn Windows>>,
    terminals: Terminals,
}

fn now() -> u32 {
    let t = rustix::time::clock_gettime(rustix::time::ClockId::Monotonic);
    (t.tv_sec * 1000 + t.tv_nsec / 1_000_000) as u32
}

pub(super) fn open(desktop: Desktop, limits: Arc<dyn Limits>) -> Result<Rules<Wlr>> {
    connect(
        Display::open()?,
        Quirks::of(desktop),
        limits,
        Physical::open(),
        othersky_windows::open(desktop),
        Terminals::installed(),
    )
}

fn connect(
    mut display: Display,
    quirks: &'static Quirks,
    limits: Arc<dyn Limits>,
    physical: Option<Physical>,
    windows: Option<Box<dyn Windows>>,
    terminals: Terminals,
) -> Result<Rules<Wlr>> {
    let reports = if quirks.mouse.tells_at_once {
        Reports::Exact
    } else {
        display.watch()?;
        Reports::Unproven { missed: 0 }
    };
    let mut desk = Wlr {
        monitors: display.monitors(),
        display,
        quirks,
        keyboard: None,
        pointer: None,
        bound: false,
        windows,
        terminals,
    };
    if let (Some(manager), Some(seat), Some(_)) = (
        &desk.display.state.keys,
        &desk.display.state.seat,
        &desk.display.state.pointers,
    ) {
        desk.keyboard = Some(manager.create_virtual_keyboard(seat, &desk.display.handle(), ()));
        desk.keymap(&[], &[])?;
        desk.make_pointer(None)?;
        desk.display.sync()?;
    }
    let trail = Trail::new(reports, desk.cursor());
    Ok(Rules::new(desk, limits, trail, physical))
}

impl Desk for Wlr {
    const SKIPS_LATE_STEPS: bool = true;

    fn abilities(&self) -> Abilities {
        Abilities {
            input: self.keyboard.is_some(),
            sees_person: false,
            tab_confirm: false,
            knows_windows: self.windows.as_ref().is_some_and(|w| w.full()),
        }
    }

    fn look(hands: &mut Rules<Self>) -> Result<Option<[f32; 2]>> {
        hands.desk.display.sync()?;
        let monitors = hands.desk.display.monitors();
        if monitors != hands.desk.monitors {
            hands.let_go();
            hands.trail.restart();
            hands.own(Owner::Person)?;
            hands.desk.monitors = monitors;
            hands.desk.make_pointer(None)?;
            bail!("Screen layout changed")
        }
        let at = hands.desk.cursor();
        if at.is_none() && hands.desk.quirks.mouse.tells_at_once && hands.cursor.aim().is_some() {
            hands.trail.seen = None;
            hands.own(Owner::Person)?;
            bail!("Cursor position lost")
        }
        Ok(at)
    }

    fn ready(hands: &mut Rules<Self>, spot: Option<Spot>, layout: &Layout) -> Result<()> {
        let desk = &mut hands.desk;
        ensure!(desk.keyboard.is_some(), "Virtual input unavailable");
        if spot.is_some() {
            let shared = desk.shared(layout)?.global;
            if desk.pointer.is_none() {
                desk.make_pointer(Some(shared))?;
            }
        }
        Ok(())
    }

    fn terminal(&mut self, limits: &dyn Limits, point: Option<[i32; 2]>) -> Result<()> {
        check_target(limits, &mut self.windows, &self.terminals, point)
    }

    fn send(&mut self, input: Input, down: bool, held: &[Input]) -> Result<()> {
        match input {
            Input::Key(code) => {
                let keyboard = self.keyboard.as_ref().context("No virtual keyboard")?;
                keyboard.key(now(), u32::from(code - 8), down.into());
                if input.modifier().is_some() {
                    keyboard.modifiers(keys::mask(held), 0, 0, 0);
                }
            }
            Input::Button(button) => {
                let pointer = self.pointer.as_ref().context("No pointer")?;
                let code = match button {
                    Button::Left => 272,
                    Button::Right => 273,
                    Button::Middle => 274,
                };
                let state = if down {
                    ButtonState::Pressed
                } else {
                    ButtonState::Released
                };
                pointer.button(now(), code, state);
                pointer.frame();
            }
            Input::Symbol(_) => bail!("A virtual keyboard types by key"),
        }
        self.display.conn.flush()?;
        Ok(())
    }

    fn step(&mut self, step: &Step, layout: &Layout) -> Result<()> {
        let at = step.to.map(|v| v as i32);
        let [x, y, w, h] = mouse::absolute(&self.monitors, self.shared(layout)?, self.bound, at)?;
        let pointer = self.pointer.as_ref().context("No pointer")?;
        if let Some([dx, dy]) = step.by {
            pointer.motion(now(), dx.into(), dy.into());
        } else if self.quirks.mouse.rounds_down {
            const UNIT: u32 = 1024;
            pointer.motion_absolute(now(), x * UNIT + 1, y * UNIT + 1, w * UNIT, h * UNIT)
        } else {
            pointer.motion_absolute(now(), x, y, w, h)
        }
        pointer.frame();
        self.display.conn.flush()?;
        Ok(())
    }

    fn scroll(&mut self, horizontal: bool, notches: i32) -> Result<()> {
        let wheel = if horizontal {
            Wheel::HorizontalScroll
        } else {
            Wheel::VerticalScroll
        };
        let pointer = self.pointer.as_ref().context("No pointer")?;
        pointer.axis_discrete(now(), wheel, 15. * f64::from(notches), notches);
        pointer.axis_source(AxisSource::Wheel);
        pointer.frame();
        self.display.conn.flush()?;
        Ok(())
    }

    fn free(hands: &mut Rules<Self>, input: Input) {
        let _ = hands.desk.send(input, false, &hands.down);
        // Let the compositor process the release before the virtual devices disappear.
        let _ = hands.desk.display.sync();
    }
}

impl Wlr {
    fn cursor(&self) -> Option<[f32; 2]> {
        let at = self.display.cursor().or_else(|| {
            self.quirks
                .mouse
                .tells_at_once
                .then(othersky_windows::hyprland_pointer)
                .flatten()
        });
        at.map(|at| at.map(|v| v as f32))
    }
}

impl Drop for Wlr {
    fn drop(&mut self) {
        if let Some(p) = &self.pointer {
            p.destroy()
        }
        if let Some(k) = &self.keyboard {
            k.destroy()
        }
        let _ = self.display.conn.flush();
    }
}

fn shortcut(shortcuts: Shortcuts, name: &str) -> Result<()> {
    let to_left = match name.to_ascii_lowercase().as_str() {
        "spotlight" | "spotlight_window" => return launcher(true),
        "space_left" => true,
        "space_right" => false,
        _ => bail!("Unsupported desktop shortcut"),
    };
    let Shortcuts::Programs {
        left,
        right,
        answers_ok,
    } = shortcuts
    else {
        bail!("No workspace IPC")
    };
    for args in if to_left { left } else { right } {
        let out = Command::new("timeout").arg("1").args(*args).output()?;
        if out.status.success() && (!answers_ok || out.stdout.trim_ascii() == b"ok") {
            return Ok(());
        }
    }
    bail!("Desktop shortcut failed")
}

#[test]
fn a_workspace_command_that_fails_leaves_it_to_the_next_one() {
    // An older Hyprland reports success for a command it doesn't know.
    const UNKNOWN: &[&str] = &["echo", "Invalid dispatcher"];
    const OK: &[&str] = &["echo", "ok"];
    const THEN_OK: &[&[&str]] = &[UNKNOWN, OK];
    const THEN_TRUE: &[&[&str]] = &[&["false"], &["true"]];
    // The first one that works is the only one.
    const ONCE: &[&[&str]] = &[OK, &["not-a-program"]];
    const NEVER: &[&[&str]] = &[UNKNOWN];
    let works = |left, answers_ok| {
        let programs = Shortcuts::Programs {
            left,
            right: &[],
            answers_ok,
        };
        shortcut(programs, "space_left").is_ok()
    };
    assert!(works(THEN_OK, true));
    assert!(works(THEN_TRUE, false));
    assert!(works(ONCE, true));
    assert!(!works(NEVER, true));
}
