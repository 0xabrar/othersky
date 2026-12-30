//! Our own rules for the mouse and keyboard, the same on every desktop: what each action means, how
//! the mouse gets somewhere, what is checked before anything is sent, and letting go of it all.
//! A `Desk` is what a desktop adds: how to send, and where the mouse is. `Typing` is how it types.
use crate::{
    Backend, Landing, Miss, Notify, Person, Physical,
    borrow::{Cursor, Owner},
    check, denied,
    names::{modifier, physical},
    path::{Path, Way, within},
    roam::roams,
    trail::Trail,
    wait,
};
use anyhow::{Context, Result, bail, ensure};
use othersky_core::{
    Abilities, Action, Axis, Button, Event, Held, Layout, Limits, OffLimits, Pace, Spot,
};
use std::{
    sync::{Arc, atomic::AtomicBool},
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Input {
    /// An XKB code.
    Key(u8),
    /// A character by its keysym. Only the portal's older way of input takes these.
    Symbol(u32),
    Button(Button),
}
impl Input {
    /// The name `wire` sends, for a modifier.
    pub fn modifier(self) -> Option<&'static str> {
        Some(match self {
            Self::Key(50 | 62) => "shift",
            Self::Key(37 | 105) => "ctrl",
            Self::Key(64 | 108) => "alt",
            Self::Key(133) => "logo",
            _ => return None,
        })
    }
}

/// One step of the way, in desktop pixels.
#[derive(Clone, Copy)]
pub(crate) struct Step {
    /// Where our last one left the mouse. None when a game may have put it back in the middle.
    pub from: Option<[f32; 2]>,
    pub to: [f32; 2],
    /// Set when the mouse is told a distance and not a place.
    pub by: Option<[f32; 2]>,
    /// Whether a button is held.
    pub drag: bool,
}

/// What is about to be sent, which decides what is checked.
#[derive(Clone, Copy)]
pub(crate) enum Gate {
    /// `roaming` keys may go to a terminal, because they lead out of it.
    Key {
        roaming: bool,
        down: bool,
    },
    /// A button going down or up.
    Press([f32; 2]),
    /// The wheel.
    Notch([f32; 2]),
    Step(Step),
}
impl Gate {
    pub const TEXT: Self = Self::Key {
        roaming: false,
        down: true,
    };
    fn point(self) -> Option<[i32; 2]> {
        match self {
            Self::Key { .. } => None,
            Self::Press(at) | Self::Notch(at) | Self::Step(Step { to: at, .. }) => Some(pixel(at)),
        }
    }
}
fn pixel(at: [f32; 2]) -> [i32; 2] {
    at.map(|v| v.round() as i32)
}

pub(crate) trait Desk: Send + Sized {
    /// With nothing held, the mouse may pass over a place that is only for the person.
    const PASSES_PRIVATE: bool = false;
    /// Each step waits for the compositor, and that can take longer than the step. Then don't replay
    /// the ones whose time is over.
    const SKIPS_LATE_STEPS: bool = false;
    /// The portal takes a number of notches. Elsewhere each is checked and sent by itself.
    const SCROLLS_AT_ONCE: bool = false;

    /// What works. Rules adds whether the person's own devices or the mouse's place show them.
    fn abilities(&self) -> Abilities;
    /// Where the desktop says the mouse is. Fails if it also says that the person took it.
    fn look(hands: &mut Rules<Self>) -> Result<Option<[f32; 2]>>;
    /// Before each action. `spot` is where it uses the mouse.
    fn ready(hands: &mut Rules<Self>, spot: Option<Spot>, layout: &Layout) -> Result<()>;
    /// Refuses a terminal at this point, or without one, where the keys go.
    fn terminal(&mut self, limits: &dyn Limits, point: Option<[i32; 2]>) -> Result<()>;

    /// The only way to send anything: all checks, and then `send`. Wayland can't hold anything still
    /// in between, so what changes fastest is asked last.
    fn guarded(
        hands: &mut Rules<Self>,
        gate: Gate,
        go: &AtomicBool,
        send: impl FnOnce(&mut Rules<Self>) -> Result<()>,
    ) -> Result<()> {
        check(go)?;
        hands.terminal(gate)?;
        hands.look()?;
        hands.private(gate)?;
        check(go)?;
        if let Gate::Press(at) | Gate::Notch(at) = gate {
            Self::arrived(hands, at)?;
        }
        if let Gate::Press(at) = gate {
            hands.limits.pressing(pixel(at));
        }
        send(hands)
    }
    /// Gives a report of the mouse's place the time to come in.
    fn settle(_: &mut Rules<Self>, _: [f32; 2], _: &AtomicBool) -> Result<()> {
        Ok(())
    }
    /// Fails if the mouse is known to be somewhere else.
    fn arrived(hands: &mut Rules<Self>, at: [f32; 2]) -> Result<()> {
        ensure!(hands.here() == Some(at), "Pointer moved");
        Ok(())
    }

    /// `held` is what is down once this is sent.
    fn send(&mut self, input: Input, down: bool, held: &[Input]) -> Result<()>;
    fn step(&mut self, step: &Step, layout: &Layout) -> Result<()>;
    /// Positive to the right and down.
    fn scroll(&mut self, horizontal: bool, notches: i32) -> Result<()>;
    /// Lets go of something that is no longer in `down`, whatever the checks say.
    fn free(hands: &mut Rules<Self>, input: Input) {
        let _ = hands.desk.send(input, false, &hands.down);
    }

    /// The size of the whole desktop, where a distance may go on past its edge.
    fn edges(&self) -> Result<Option<[f32; 2]>> {
        Ok(None)
    }
    /// Whether the mouse gets onto the shared screen in one jump. `landed` then sees to it that it
    /// got where it should.
    fn jumps(&self) -> bool {
        false
    }
    fn landed(
        _: &mut Rules<Self>,
        _from: [f32; 2],
        _: Step,
        _: &Layout,
        _: &AtomicBool,
    ) -> Result<()> {
        Ok(())
    }
    /// The mouse becomes ours, or the person's again.
    fn borrow(&self, _ours: bool) -> Result<()> {
        Ok(())
    }
}

/// How text and keys get typed, which is really different on each.
pub(crate) trait Typing: Desk {
    fn press(hands: &mut Rules<Self>, name: &str, mods: &[String], go: &AtomicBool) -> Result<()>;
    fn type_text(hands: &mut Rules<Self>, text: &str, go: &AtomicBool) -> Result<()>;
    fn shortcut(hands: &mut Rules<Self>, name: &str, go: &AtomicBool) -> Result<()>;
}

pub(crate) struct Rules<D: Desk> {
    pub desk: D,
    pub limits: Arc<dyn Limits>,
    /// In the order they went down.
    pub down: Vec<Input>,
    pub cursor: Cursor,
    pub trail: Trail,
    pub person: Person,
    /// The person's own devices, where they can be read.
    physical: Option<Physical>,
}

impl<D: Desk> Rules<D> {
    pub fn new(desk: D, limits: Arc<dyn Limits>, trail: Trail, physical: Option<Physical>) -> Self {
        Self {
            desk,
            limits,
            down: vec![],
            cursor: Cursor::default(),
            trail,
            person: Person::default(),
            physical,
        }
    }

    pub fn own(&mut self, next: Owner) -> Result<()> {
        self.cursor.owner.transition(next, |ours| {
            self.desk.borrow(ours)?;
            if let Some(notify) = &self.cursor.notify {
                notify(Event::Borrowed(ours));
            }
            Ok(())
        })
    }
    /// Where the mouse is, as far as we know.
    pub fn here(&self) -> Option<[f32; 2]> {
        self.cursor.aim().or(self.trail.seen)
    }
    pub fn dragging(&self) -> bool {
        self.down.iter().any(|i| matches!(i, Input::Button(_)))
    }

    /// Fails, and gives the mouse back, if the person took it.
    pub fn look(&mut self) -> Result<()> {
        let at = D::look(self)?;
        let mut moved = false;
        if let Some(devices) = &mut self.physical {
            let next = devices.person();
            // It may cover only some devices. Keep a newer move that only the place gave away.
            moved = next.moved > self.person.moved;
            self.person.moved = self.person.moved.max(next.moved);
            self.person.acted = next.acted;
        }
        let (aim, devices, now) = (self.cursor.aim(), self.physical.is_some(), Instant::now());
        if self.trail.taken(at, aim, devices, now) {
            moved = true;
            self.person.moved = Some(now);
        }
        if moved {
            self.own(Owner::Person)?;
            bail!("Mouse taken")
        }
        Ok(())
    }
    pub fn terminal(&mut self, gate: Gate) -> Result<()> {
        match gate {
            Gate::Key { roaming: true, .. } | Gate::Step(Step { drag: false, .. }) => Ok(()),
            _ => self.desk.terminal(&*self.limits, gate.point()),
        }
    }
    pub fn private(&self, gate: Gate) -> Result<()> {
        let private = match (gate, gate.point()) {
            (Gate::Step(Step { drag: false, .. }), _) if D::PASSES_PRIVATE => false,
            (_, Some(at)) => self.limits.private_at(at),
            (_, None) => self.limits.private_keys(),
        };
        if private {
            return Err(denied(OffLimits::JustYou));
        }
        Ok(())
    }

    pub fn deliver(&mut self, input: Input, down: bool) -> Result<()> {
        if down {
            self.down.push(input);
        } else {
            self.down.retain(|i| *i != input);
        }
        let sent = self.desk.send(input, down, &self.down);
        if sent.is_err() && !down {
            // Still held, so letting go of everything tries again.
            self.down.push(input);
        }
        sent
    }
    /// Presses something or lets go of it. Nothing happens if it is that way already.
    pub fn edge(&mut self, input: Input, down: bool, go: &AtomicBool) -> Result<()> {
        if self.down.contains(&input) == down {
            return Ok(());
        }
        let gate = if let Input::Button(_) = input {
            let at = self.here().context("Unknown pointer position")?;
            D::settle(self, at, go)?;
            Gate::Press(at)
        } else {
            let roaming = self.roaming(input);
            Gate::Key { roaming, down }
        };
        D::guarded(self, gate, go, |hands| hands.deliver(input, down))
    }
    pub fn roaming(&self, input: Input) -> bool {
        matches!(input, Input::Key(key)
            if roams(key, |other| self.down.contains(&Input::Key(other))))
    }
    pub fn tap(&mut self, input: Input, go: &AtomicBool) -> Result<()> {
        ensure!(!self.down.contains(&input), "Input already held");
        self.edge(input, true, go)?;
        self.edge(input, false, go)
    }
    pub fn modifiers(&mut self, names: &[String], shift: bool, go: &AtomicBool) -> Result<()> {
        for name in names {
            let code = modifier(name).context("Invalid shortcut modifier")?;
            self.edge(Input::Key(code), true, go)?;
        }
        if shift && !self.down.contains(&Input::Key(62)) {
            self.edge(Input::Key(50), true, go)?;
        }
        Ok(())
    }
    /// Lets go of the newest until this many are left.
    pub fn release_to(&mut self, count: usize, go: &AtomicBool) -> Result<()> {
        while self.down.len() > count {
            self.edge(self.down[self.down.len() - 1], false, go)?;
        }
        Ok(())
    }
    /// Literal text must not become a shortcut under a held modifier.
    pub fn without_modifiers(
        &mut self,
        go: &AtomicBool,
        write: impl FnOnce(&mut Self) -> Result<()>,
    ) -> Result<()> {
        let held = self.down.iter().copied();
        let held: Vec<_> = held.filter(|input| input.modifier().is_some()).collect();
        for &input in held.iter().rev() {
            self.edge(input, false, go)?;
        }
        write(self)?;
        for input in held {
            self.edge(input, true, go)?;
        }
        Ok(())
    }
    pub fn let_go(&mut self) {
        while let Some(input) = self.down.pop() {
            D::free(self, input);
        }
    }

    /// Using the mouse where it is makes it ours too.
    fn claim(&mut self, at: [f32; 2], layout: &Layout) -> Result<()> {
        if self.cursor.aim().is_none() {
            self.own(Owner::Othersky { aim: at })?;
            self.cursor.follow(layout, at);
        }
        Ok(())
    }
    fn press_button(
        &mut self,
        button: Button,
        at: [f32; 2],
        layout: &Layout,
        go: &AtomicBool,
    ) -> Result<()> {
        self.edge(Input::Button(button), true, go)?;
        self.claim(at, layout)
    }
    fn glide(&mut self, path: Path, layout: &Layout, pace: Pace, go: &AtomicBool) -> Result<()> {
        let drag = self.dragging();
        let past = matches!(path.way, Way::Past(_));
        let jump = !drag && self.desk.jumps() && layout.to_picture(path.start).is_none();
        let ms = if jump || path.start == path.end {
            0
        } else {
            pace.glide_ms().max(if drag { 64 } else { 0 })
        };
        let steps = ms.div_ceil(8).max(1);
        let due = |i: u64| Duration::from_millis(ms * i / steps);
        let follow = drag || path.way != Way::To;
        let start = Instant::now();
        let mut previous = path.start;
        let mut announced = follow;
        for i in 1..=steps {
            wait(due(i).saturating_sub(start.elapsed()), go)?;
            let next = path.at(i as f32 / steps as f32);
            // Coming from another monitor, stay put until the path reaches the shared one.
            if !past && layout.to_picture(next).is_none() {
                continue;
            }
            let from = if past && !drag {
                self.look()?;
                None
            } else {
                Some(self.cursor.aim().unwrap_or(path.start))
            };
            let mut step = Step {
                from,
                to: next,
                by: None,
                drag,
            };
            if path.way != Way::To {
                let by = [next[0] - previous[0], next[1] - previous[1]];
                step.by = Some(by);
                if let Way::Past(edges) = path.way {
                    let [x, y] = from.or(self.trail.seen).unwrap_or(path.start);
                    step.to = within(edges, [x + by[0], y + by[1]]);
                }
            }
            if D::SKIPS_LATE_STEPS && i < steps && start.elapsed() >= due(i + 1) {
                self.private(Gate::Step(step))?;
                continue;
            }
            D::guarded(self, Gate::Step(step), go, |hands| {
                hands.desk.step(&step, layout)?;
                hands.trail.sent(step.to, Instant::now());
                let first = hands.cursor.aim().is_none();
                hands.own(Owner::Othersky { aim: step.to })?;
                if !std::mem::replace(&mut announced, true) {
                    if first {
                        hands.cursor.follow(layout, path.start);
                    }
                    hands.cursor.point(layout, path.end, ms);
                }
                Ok(())
            })?;
            if jump {
                D::landed(self, path.start, step, layout, go)?;
            }
            if follow {
                self.cursor.follow(layout, step.to);
            }
            previous = next;
        }
        check(go)
    }

    fn mouse(
        &mut self,
        action: &Action,
        spot: Spot,
        layout: &Layout,
        pace: Pace,
        go: &AtomicBool,
    ) -> Result<()> {
        let drag = self.dragging();
        if spot != [Axis::Stay; 2] {
            // A game that holds the mouse turns by a distance, also past the edge.
            let edges = if matches!(action, Action::Move(_))
                && !spot.iter().any(|axis| matches!(axis, Axis::At(_)))
            {
                self.desk.edges()?
            } else {
                None
            };
            // It may put the mouse back in the middle between two of them. Everything else starts
            // from our last place, so a displaced mouse can't quietly redirect a click.
            let known = if edges.is_some() && !drag {
                self.trail.seen
            } else {
                self.here()
            };
            let origin = match (known, spot) {
                (Some(at), _) => at,
                (None, [Axis::At(x), Axis::At(y)]) if !drag => layout
                    .to_desktop([x, y])
                    .context("Outside shared screen")?
                    .map(f32::round),
                _ => bail!("Unknown pointer position"),
            };
            let path = match edges {
                Some(edges) => Path::past(origin, spot, layout, edges)?,
                None => Path::new(origin, spot, layout, drag)?,
            };
            self.glide(path, layout, pace, go)?;
        }
        let at = self.here().context("Unknown pointer position")?;
        ensure!(
            layout.to_picture(at).is_some(),
            "Pointer outside shared screen"
        );
        match *action {
            Action::Hold(Held::Button(button, _)) => self.press_button(button, at, layout, go)?,
            Action::Click { button, times, .. } => {
                let input = Input::Button(button);
                ensure!(!self.down.contains(&input), "Input already held");
                for _ in 0..times {
                    self.press_button(button, at, layout, go)?;
                    self.edge(input, false, go)?;
                }
            }
            Action::Drag { button, to, .. } => {
                let path = to
                    .map(|spot| Path::new(at, spot, layout, true))
                    .transpose()?;
                // Nothing goes down unless the whole way is free.
                for i in 1..=8 {
                    if let Some(path) = &path {
                        let step = Step {
                            from: None,
                            to: path.at(i as f32 / 8.),
                            by: None,
                            drag: true,
                        };
                        D::guarded(self, Gate::Step(step), go, |_| Ok(()))?;
                    }
                }
                self.press_button(button, at, layout, go)?;
                if let Some(path) = path {
                    self.glide(path, layout, pace, go)?;
                    self.edge(Input::Button(button), false, go)?;
                }
            }
            Action::Scroll { right, down, .. } => {
                for (horizontal, mut left) in [(false, down), (true, right)] {
                    while left != 0 {
                        let notches = if D::SCROLLS_AT_ONCE {
                            left
                        } else {
                            left.signum()
                        };
                        D::settle(self, at, go)?;
                        D::guarded(self, Gate::Notch(at), go, |hands| {
                            hands.desk.scroll(horizontal, notches)
                        })?;
                        self.claim(at, layout)?;
                        left -= notches;
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }
}

impl<D: Typing> Rules<D> {
    fn execute(
        &mut self,
        action: &Action,
        layout: &Layout,
        pace: Pace,
        go: &AtomicBool,
    ) -> Result<()> {
        check(go)?;
        self.look()?;
        let spot = match *action {
            Action::Move(at)
            | Action::Click { at, .. }
            | Action::Scroll { at, .. }
            | Action::Drag { from: at, .. }
            | Action::Hold(Held::Button(_, at)) => Some(at),
            _ => None,
        };
        D::ready(self, spot, layout)?;
        if let Some(spot) = spot {
            self.mouse(action, spot, layout, pace, go)?;
            return check(go);
        }
        match action {
            Action::Release(None) => self.release_to(0, go)?,
            Action::Release(Some(Held::Button(button, _))) => {
                self.edge(Input::Button(*button), false, go)?;
            }
            Action::Hold(Held::Key(name)) | Action::Release(Some(Held::Key(name))) => {
                let (code, _) = physical(name).context("Unknown physical key")?;
                self.edge(Input::Key(code), matches!(action, Action::Hold(_)), go)?;
            }
            Action::Press(name) => D::press(self, name, &[], go)?,
            Action::Chord(keys) => {
                let (name, mods) = keys.split_last().context("Empty shortcut")?;
                D::press(self, name, mods, go)?;
            }
            Action::Shortcut(name) => D::shortcut(self, name, go)?,
            Action::Type(text) if text.is_empty() => {}
            Action::Type(text) => D::type_text(self, text, go)?,
            Action::Wait(duration) => {
                let start = Instant::now();
                while start.elapsed() < *duration {
                    let left = duration.saturating_sub(start.elapsed());
                    wait(left.min(Duration::from_millis(10)), go)?;
                    self.look()?;
                }
            }
            _ => unreachable!("has a spot"),
        }
        check(go)
    }
}

impl<D: Typing> Backend for Rules<D> {
    fn abilities(&self) -> Abilities {
        let desk = self.desk.abilities();
        Abilities {
            sees_person: desk.sees_person || self.physical.is_some() || self.trail.follows(),
            ..desk
        }
    }
    fn on_pointer(&mut self, notify: Notify) {
        self.cursor.notify = Some(notify);
    }
    fn person(&mut self) -> Person {
        if self.look().is_err() {
            self.let_go();
        }
        self.person
    }
    fn run(
        &mut self,
        action: &Action,
        layout: &Layout,
        pace: Pace,
        go: &AtomicBool,
    ) -> Result<Landing, Miss> {
        if let Err(error) = self.execute(action, layout, pace, go) {
            self.let_go();
            // A cancelled glide may have announced a destination it never reached.
            if let Some(at) = self.cursor.aim() {
                self.cursor.follow(layout, at);
            }
            return Err(Miss::from(error, go));
        }
        let pointer = self.here().and_then(|at| layout.to_picture(at));
        Ok(Landing {
            pointer: pointer.unwrap_or([-1.; 2]),
        })
    }
    fn held(&self) -> Vec<String> {
        let mut names = vec![];
        for name in self.down.iter().filter_map(|input| input.modifier()) {
            if !names.iter().any(|n| n == name) {
                names.push(name.to_owned());
            }
        }
        names
    }
    fn let_go(&mut self) {
        Rules::let_go(self);
    }
}

impl<D: Desk> Drop for Rules<D> {
    fn drop(&mut self) {
        self.let_go();
        let _ = self.own(Owner::Person);
    }
}
