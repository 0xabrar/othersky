//! What the engine reports.
use super::*;
use othersky_core::Phase;

impl App {
    pub(super) fn event(&mut self, event: Event) {
        match event {
            Event::Phase(Phase::Off) => self.reset(),
            Event::Phase(Phase::Connecting) => self.connecting(),
            Event::Layout(layout) => {
                self.sharing.seen =
                    (self.quirks.picker == Picker::Person).then(|| layout.screen.id.clone());
                let chooses = self.session.as_mut().is_some_and(|s| {
                    s.pictured = true;
                    std::mem::take(&mut s.chooses)
                });
                if chooses {
                    self.choose(layout.screen.id.clone())
                }
                self.push(Do::Layout(layout))
            }
            Event::Account(account) => {
                self.sign_in(&account);
                self.account = account.clone();
                self.push(Do::Account(account))
            }
            Event::Devices(devices) => {
                self.no_microphone = devices.microphones.is_empty();
                self.push(Do::Devices(devices))
            }
            Event::Heard { start } => {
                // A voice in the room must not start it behind a lock screen.
                if start != self.on() && !(start && self.away()) {
                    self.note("start or stop phrase");
                    self.power()
                }
            }
            Event::Trouble(trouble) => self.trouble(trouble),
            // What was on its way when it was turned off is about nothing now.
            event => {
                if self.on() {
                    self.during(event)
                }
            }
        }
    }

    /// The engine began, or it begins again by itself without going off in between.
    fn connecting(&mut self) {
        let s = self.session.get_or_insert_with(Session::new);
        (s.checking, s.busy, s.talking) = (false, false, false);
        s.task.clear();
        if let Some(Restart::Asked(topic)) = self.sharing.restart {
            self.sharing.restart = Some(Restart::Connecting(topic))
        }
        if std::mem::take(&mut s.pictured) {
            s.view_only = false;
            self.push(Do::Disconnect)
        }
        self.dismiss();
        let already = self
            .session
            .as_ref()
            .is_some_and(|s| matches!(s.activity, Activity::Connecting { .. }));
        if !already {
            self.set(Activity::Connecting { typed: vec![] })
        }
    }

    /// What only counts while it is on.
    fn during(&mut self, event: Event) {
        let Some(s) = &mut self.session else { return };
        match event {
            Event::Phase(phase) => {
                s.checking = phase == Phase::Checking;
                if let Some(Restart::Connecting(topic)) = self.sharing.restart {
                    self.sharing.restart = Some(Restart::Done(topic, self.now + ms(2200)));
                    self.show_fresh()
                }
                if self.asking() {
                    // The question stays until it is answered or taken back.
                } else if phase == Phase::Listening {
                    self.listening()
                } else {
                    self.work()
                }
            }
            // Our settings lie over every window, so they have to make room.
            Event::DesktopAsks if self.panes.open == Pane::Settings => self.close(),
            Event::DesktopAsks => {}
            Event::Abilities(abilities) => {
                s.view_only = !abilities.input;
                self.choice_keys = abilities.tab_confirm;
                if !self.choice_keys {
                    self.push(Do::WatchDevices)
                }
            }
            Event::Task(task) => s.task = task.split_whitespace().collect::<Vec<_>>().join(" "),
            Event::Busy(yes) => s.busy = yes,
            Event::Talking(yes) => s.talking = yes,
            Event::Yielding(yes) => s.yielding = yes,
            Event::Speaking(level) => s.speaking = level.clamp(0., 1.),
            Event::Hearing(level) => {
                s.level = if s.muted { 0. } else { level.clamp(0., 1.) };
                let level = s.level;
                if self.panes.open == Pane::Settings || level == 0. {
                    self.push(Do::Meter(level))
                }
            }
            Event::Plan(plan) => {
                s.plan_asks = plan.question.is_some();
                s.task = if plan.step.is_empty() {
                    plan.goal
                } else {
                    plan.step
                };
                self.push(Do::PlanQuestion(plan.question))
            }
            // Ours shows only while the person's own arrow is hidden.
            Event::Borrowed(true) => {}
            Event::Borrowed(false) => self.push(Do::Leave),
            Event::Pointer { to, ms } => self.push(Do::Aim { to, ms }),
            Event::PointerAt(at) => self.push(Do::Follow(at)),
            Event::Draw(draw) => self.push(Do::Draw(draw)),
            Event::Ask(question) => self.ask(question),
            Event::AskOver(id) => {
                if self.asked().is_some_and(|q| q.id == id) {
                    self.dismiss()
                }
            }
            Event::Layout(_)
            | Event::Account(_)
            | Event::Devices(_)
            | Event::Heard { .. }
            | Event::Trouble(_) => unreachable!("these count whether it is on or off"),
        }
    }
    fn listening(&mut self) {
        let Some(s) = &mut self.session else { return };
        s.task.clear();
        let view_only = std::mem::take(&mut s.view_only);
        let typed = match &mut s.activity {
            Activity::Connecting { typed } => std::mem::take(typed),
            _ => vec![],
        };
        self.set(Activity::Listening);
        if view_only {
            let what = "Skydive can see your screen but can’t click or type.";
            self.problem(what.into(), 0, Leads::Nowhere)
        }
        for text in typed {
            self.say(text)
        }
    }
}
