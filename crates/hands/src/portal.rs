//! GNOME and Plasma. A grant selects exactly one input transport for its lifetime.
mod eis;
mod keys;
#[cfg(test)]
mod tests;
use crate::{
    Physical,
    borrow::Owner,
    check, check_target,
    rules::{Desk, Gate, Input, Rules, Step, Typing},
    trail::{LAG, Reports, Trail, close},
    wait,
};
use anyhow::{Context, Result, bail, ensure};
use othersky_core::{Abilities, Button, Desktop, Layout, Limits, Spot};
use othersky_desktops::Quirks;
use othersky_portal::{Desktop as Grant, Input as Way, Notify as Message};
use othersky_windows::{Terminals, Windows};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

enum Transport {
    View,
    Bus,
    Eis(eis::Eis),
}

pub(super) struct Portal {
    quirks: &'static Quirks,
    grant: Arc<Grant>,
    transport: Transport,
    windows: Option<Box<dyn Windows>>,
    terminals: Terminals,
}

pub(super) fn open(
    desktop: Desktop,
    limits: Arc<dyn Limits>,
    grant: Arc<Grant>,
) -> Result<Rules<Portal>> {
    let input = grant.input.lock().unwrap().take();
    let transport = match input.context("Input already open")? {
        Way::View => Transport::View,
        Way::Bus => Transport::Bus,
        Way::Eis(fd) => Transport::Eis(eis::Eis::open(fd)?),
    };
    let physical = Physical::open();
    if let Transport::Eis(eis) = &transport {
        ensure!(
            !eis.update_regions(&grant) || grant.workspace.is_none(),
            "No matching input region"
        );
    }
    // Give the first PipeWire frame a chance to report cursor support before the offer.
    let start = Instant::now();
    while physical.is_none()
        && !grant.metadata.load(Ordering::Acquire)
        && start.elapsed() < Duration::from_secs(1)
    {
        grant.check()?;
        thread::sleep(Duration::from_millis(10));
    }
    let desk = Portal {
        quirks: Quirks::of(desktop),
        grant,
        transport,
        windows: othersky_windows::open(desktop),
        terminals: Terminals::installed(),
    };
    Ok(rules(desk, limits, physical))
}

fn rules(desk: Portal, limits: Arc<dyn Limits>, physical: Option<Physical>) -> Rules<Portal> {
    let rect = desk.grant.monitor.lock().unwrap().rect;
    let reports = Reports::Late {
        slowed: desk.quirks.mouse.slow_at_edges.then_some(rect),
    };
    let seen = *desk.grant.pointer.lock().unwrap();
    Rules::new(desk, limits, Trail::new(reports, seen), physical)
}

impl Desk for Portal {
    const SCROLLS_AT_ONCE: bool = true;

    fn abilities(&self) -> Abilities {
        Abilities {
            input: !matches!(self.transport, Transport::View),
            sees_person: self.grant.metadata.load(Ordering::Acquire),
            tab_confirm: false,
            knows_windows: self.windows.as_ref().is_some_and(|w| w.full()),
        }
    }

    fn look(hands: &mut Rules<Self>) -> Result<Option<[f32; 2]>> {
        let desk = &mut hands.desk;
        desk.grant.check()?;
        if let Transport::Eis(eis) = &mut desk.transport {
            let revision = eis.revision;
            eis.poll()?;
            let same = revision == eis.revision;
            if eis.update_regions(&desk.grant) {
                hands.own(Owner::Person)?;
                bail!("Screen layout changed")
            }
            ensure!(same, "Keyboard layout changed");
        }
        Ok(*hands.desk.grant.pointer.lock().unwrap())
    }

    fn ready(hands: &mut Rules<Self>, _: Option<Spot>, layout: &Layout) -> Result<()> {
        ensure!(
            !matches!(hands.desk.transport, Transport::View),
            "View only"
        );
        ensure!(
            layout.screen.desktop == hands.desk.grant.monitor.lock().unwrap().rect,
            "Screen layout changed"
        );
        Ok(())
    }

    fn terminal(&mut self, limits: &dyn Limits, point: Option<[i32; 2]>) -> Result<()> {
        check_target(limits, &mut self.windows, &self.terminals, point)
    }

    fn settle(hands: &mut Rules<Self>, at: [f32; 2], go: &AtomicBool) -> Result<()> {
        let start = Instant::now();
        loop {
            hands.look()?;
            let arrived = Self::arrived(hands, at).is_ok();
            let waited = start.elapsed() >= LAG;
            // A place that is only late should still get the chance to arrive.
            if arrived && (waited || hands.trail.seen.is_some()) {
                return Ok(());
            }
            ensure!(!waited, "Pointer position not confirmed");
            wait(Duration::from_millis(4), go)?;
        }
    }

    /// Desktops hide the pointer while someone types, and then report no place. Without one, it is
    /// still where we put it.
    fn arrived(hands: &mut Rules<Self>, at: [f32; 2]) -> Result<()> {
        let Some(seen) = hands.trail.seen else {
            return Ok(());
        };
        if let Some(layout) = &hands.desk.grant.workspace {
            ensure!(
                layout.output.contains(seen.map(|v| v.floor() as i32)),
                "Outside shared monitor"
            );
        }
        ensure!(close(seen, at), "Pointer moved");
        Ok(())
    }

    fn send(&mut self, input: Input, down: bool, _: &[Input]) -> Result<()> {
        self.notify(match input {
            Input::Key(code) => Message::Key(i32::from(code) - 8, down),
            Input::Symbol(sym) => Message::Symbol(sym as i32, down),
            Input::Button(Button::Left) => Message::Button(272, down),
            Input::Button(Button::Right) => Message::Button(273, down),
            Input::Button(Button::Middle) => Message::Button(274, down),
        })
    }

    fn step(&mut self, step: &Step, _: &Layout) -> Result<()> {
        let [x, y, ..] = self.grant.monitor.lock().unwrap().rect.map(|v| v as f32);
        self.notify(Message::Motion(
            (step.to[0] - x).into(),
            (step.to[1] - y).into(),
        ))
    }

    fn scroll(&mut self, horizontal: bool, notches: i32) -> Result<()> {
        self.notify(Message::Scroll(horizontal, notches))
    }

    /// Where an edge slows the mouse, enter the shared screen directly, then set the absolute
    /// position again inside it.
    fn jumps(&self) -> bool {
        self.quirks.mouse.slow_at_edges
    }
    fn landed(
        hands: &mut Rules<Self>,
        from: [f32; 2],
        step: Step,
        layout: &Layout,
        go: &AtomicBool,
    ) -> Result<()> {
        let started = Instant::now();
        while hands.trail.seen == Some(from) && started.elapsed() < LAG {
            wait(Duration::from_millis(4), go)?;
            hands.look()?;
        }
        if hands.trail.seen.is_none() || Self::arrived(hands, step.to).is_err() {
            Self::guarded(hands, Gate::Step(step), go, |hands| {
                hands.desk.step(&step, layout)
            })?;
        }
        Self::settle(hands, step.to, go)
    }
}

impl Portal {
    fn notify(&self, event: Message) -> Result<()> {
        match &self.transport {
            Transport::View => bail!("View only"),
            Transport::Bus => Ok(self.grant.notify(event)?),
            Transport::Eis(eis) => eis.send(event, &self.grant),
        }
    }
}
