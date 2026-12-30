//! What is true about othersky, and what follows from it. An [`Input`] and the time go in, and a
//! list of things to [`Do`] comes out. There are no windows, clocks, threads or files here, so a
//! test can play every rule on every desktop.
//!
//! A fact that only makes sense in one state lives inside that state: what is typed ahead while it
//! connects, the first Escape while it works, and everything about a question.
mod clicks;
mod events;
mod messages;
mod notices;
mod panes;
mod question;
mod sharing;
mod shortcut;
#[cfg(test)]
mod tests;

pub use clicks::Click;
use clicks::{Escapes, by_skydive, fresh, matching, may_toggle};
pub use messages::{Add, Do, Input};
use notices::{Leads, Notice};
pub use panes::Pane;
use panes::Panes;
use question::Asked;
pub use sharing::{Fresh, Topic};
use sharing::{Restart, Sharing};

use crate::{
    keys::{Pair, Recorder, Step, used_here},
    place::Screen,
    settings::{Place, Settings},
    state::{Facts, Mood},
};
use othersky_away::Away;
use othersky_core::{
    Account, Devices, Draw, Event, Intent, Layout, Options, Question, Share, Trouble,
};
use othersky_desktops::{Picker, Quirks, Replug, Sees};
use othersky_engine::AnswerBy;
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

const fn ms(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

enum Activity {
    /// What was typed ahead goes out once it is connected.
    Connecting {
        typed: Vec<String>,
    },
    Listening,
    Working(Escapes),
    Waiting(Asked),
}

/// From the moment it is turned on until it is off.
struct Session {
    activity: Activity,
    muted: bool,
    /// What it says it is doing.
    task: String,
    checking: bool,
    busy: bool,
    talking: bool,
    yielding: bool,
    /// The plan asks something. The person answers by typing or talking.
    plan_asks: bool,
    /// The person only allowed it to look, and hasn't been told what that means.
    view_only: bool,
    /// The first picture has come.
    pictured: bool,
    /// The person started it without the screen it used before, so the one it gets is their choice.
    chooses: bool,
    /// The word "Stopped" stays until then.
    stopped: Option<Instant>,
    /// The person's voice and Skydive's, 0 to 1.
    level: f32,
    speaking: f32,
}
impl Session {
    fn new() -> Self {
        Self {
            activity: Activity::Connecting { typed: vec![] },
            muted: false,
            task: String::new(),
            checking: false,
            busy: false,
            talking: false,
            yielding: false,
            plan_asks: false,
            view_only: false,
            pictured: false,
            chooses: false,
            stopped: None,
            level: 0.,
            speaking: 0.,
        }
    }
}

/// Everything the sky is told. It moves by itself, so it only hears about changes.
#[derive(Clone, PartialEq)]
pub struct Look {
    pub mood: Mood,
    pub hears: bool,
    pub muted: bool,
    pub task: String,
    pub pane: Pane,
    pub reveal: bool,
    pub voice: f32,
    pub speaking: f32,
    pub notes: u64,
}

pub struct App {
    quirks: &'static Quirks,
    pub prefs: Settings,
    /// None while it is off.
    session: Option<Session>,
    asleep: bool,
    locked: bool,

    panes: Panes,
    notice: Notice,
    sharing: Sharing,
    /// The shortcut being chosen.
    choosing: Option<Recorder>,

    /// When the person last clicked, and Skydive, where the desktop says whose click it is.
    clicked: Option<Instant>,
    poked: Option<Instant>,
    /// Tab and Escape answer a question.
    pub choice_keys: bool,

    account: Account,
    no_microphone: bool,

    notes: u64,
    /// The mouse has rested by then.
    rests: Option<Instant>,
    /// The words and buttons show until then, because Othersky was started again.
    reveal: Option<Instant>,
    /// The next change of the words lands at once.
    snap: bool,

    /// The moment of the input being handled, and what follows from it.
    now: Instant,
    todo: Vec<Do>,
}

impl App {
    pub fn new(
        quirks: &'static Quirks,
        prefs: Settings,
        screens: Vec<Screen>,
        choice_keys: bool,
        now: Instant,
    ) -> Self {
        let sent = prefs.options(quirks.picker, &screens);
        Self {
            quirks,
            prefs,
            session: None,
            asleep: false,
            locked: false,
            panes: Panes {
                open: Pane::Closed,
                blurred: None,
                left: None,
            },
            notice: Notice {
                leads: Leads::Settings,
                goes: None,
            },
            sharing: Sharing {
                screens,
                seen: None,
                share: sent.share.clone(),
                sent,
                restart: None,
            },
            choosing: None,
            clicked: None,
            poked: None,
            choice_keys,
            account: Account::Checking,
            no_microphone: false,
            notes: 0,
            rests: None,
            reveal: None,
            snap: true,
            now,
            todo: vec![],
        }
    }

    pub fn on(&self) -> bool {
        self.session.is_some()
    }
    pub fn asking(&self) -> bool {
        self.asked().is_some()
    }
    pub fn choosing(&self) -> bool {
        self.choosing.is_some()
    }
    /// For the sky, and whether the change should land at once.
    pub fn look(&mut self) -> (Look, bool) {
        let session = self.session.as_ref();
        let facts = self.facts();
        let look = Look {
            mood: facts.mood(),
            hears: facts.hears(),
            muted: facts.muted,
            task: session.map_or(String::new(), |s| s.task.clone()),
            pane: self.panes.open,
            reveal: self.reveal.is_some(),
            voice: session.map_or(0., |s| s.level),
            speaking: session.map_or(0., |s| s.speaking),
            notes: self.notes,
        };
        (look, std::mem::take(&mut self.snap))
    }
    /// When [`Input::Time`] next changes something.
    pub fn next(&self) -> Option<Instant> {
        [
            self.choosing.as_ref().and_then(|r| r.settle),
            self.notice.goes,
            self.panes.blurred,
            self.asked().map(|q| q.until),
            self.rests,
            self.session.as_ref().and_then(|s| s.stopped),
            self.reveal,
            match self.sharing.restart {
                Some(Restart::Done(_, until)) => Some(until),
                _ => None,
            },
        ]
        .into_iter()
        .flatten()
        .min()
    }

    pub fn handle(&mut self, input: Input, now: Instant) -> Vec<Do> {
        self.now = now;
        self.take(input);
        std::mem::take(&mut self.todo)
    }
    fn take(&mut self, input: Input) {
        match input {
            Input::Event(event) => self.event(event),
            Input::Time => self.time(),
            Input::Power(click) if self.skydives(click) => {
                self.note("ignored: Skydive clicked stop")
            }
            Input::Power(_) => {
                self.note("click on the sky or its power button");
                self.power();
                self.give_back_keys()
            }
            // A desktop can keep a shortcut to itself while new keys are chosen, and only say it
            // was used.
            Input::Toggle if self.choosing() => self.used_while_choosing(0),
            Input::ToggleMute { .. } if self.choosing() => self.used_while_choosing(1),
            Input::Toggle => self.power(),
            Input::ToggleMute { person } => {
                self.snap = true;
                self.mute(person)
            }
            Input::Mute { press } => {
                // Where no device can be read, a click is theirs unless Skydive is at work.
                let blind = self.quirks.sees == Sees::OurWindows
                    && press.is_none()
                    && !self.session.as_ref().is_some_and(|s| s.busy);
                let press = self.clicked.take().or(press.flatten());
                self.mute(self.within(press, ms(2000)) || blind);
                self.give_back_keys()
            }
            Input::Clicked { person } => {
                self.clicked = person.then_some(self.now);
                self.poked = (!person).then_some(self.now)
            }
            Input::Away(away) => {
                match away {
                    Away::Asleep(yes) => self.asleep = yes,
                    Away::Locked(yes) => self.locked = yes,
                }
                if self.on() && self.away() {
                    self.note("asleep or locked");
                    self.power()
                }
            }
            Input::Escape(time) => self.escape(time),
            Input::Say { text, up } => {
                self.snap = true;
                self.close();
                if self.asking() {
                    let yes = text.trim().eq_ignore_ascii_case("yes");
                    self.answer(yes, up, AnswerBy::Typed);
                    if yes {
                        return;
                    }
                }
                match self.session.as_mut().map(|s| &mut s.activity) {
                    Some(Activity::Connecting { typed }) => typed.push(text),
                    Some(_) => self.say(text),
                    None => {}
                }
            }
            Input::Shown(id, bounds) => self.shown(id, bounds),
            Input::ChoiceKey { yes, up } => self.choice_key(yes, up),
            Input::Confirm {
                id,
                down,
                press,
                up,
            } => self.confirm(id, down, press, up),
            Input::Lost => self.answer(false, false, AnswerBy::Time),
            // Nobody would know that Skydive sees the screen, or could stop it.
            Input::Unseen { for_good } => {
                if self.on() {
                    self.note("the sky can't be drawn");
                    self.power()
                }
                if for_good {
                    self.tell(Intent::Quit);
                    self.push(Do::Quit)
                }
            }
            Input::Faded => {
                if !self.asking() {
                    self.push(Do::TakeDown)
                }
            }
            Input::Type => self.open(Pane::Entry, 0),
            // Pressing the settings button can close them by itself, by taking their focus.
            Input::Settings => {
                let left = self.panes.left.take();
                let just_left = self.within(left, ms(500));
                if self.panes.open == Pane::Settings {
                    self.close()
                } else if !just_left {
                    self.open(Pane::Settings, 0)
                }
            }
            Input::Close => {
                self.snap |= self.panes.open == Pane::Entry;
                self.close()
            }
            Input::GiveWay => self.close(),
            Input::Again if self.sky_shows() => self.reveal = Some(self.now + ms(2000)),
            Input::Again => self.open(Pane::Settings, 0),
            Input::Blur => self.panes.blurred = Some(self.now + ms(150)),
            // Going from typing to settings reuses the window, so focus leaves and comes back.
            Input::Focus => self.panes.blurred = None,
            Input::Elsewhere => {
                self.panes.left = (self.panes.open == Pane::Settings).then_some(self.now);
                self.close()
            }
            Input::Problem(message, page) => self.problem(message, page, Leads::Settings),
            Input::Help(page) => self.follow(page),
            Input::NoticeHover(over) => {
                if !self.signing_in() {
                    self.notice.goes = (!over).then_some(self.now)
                }
            }
            Input::Arrived(n) => self.notes += n,
            Input::Mouse(person) => {
                self.rests = person.then(|| self.now + ms(300));
                if !person {
                    self.push(Do::Hover(false))
                }
            }
            Input::Account => match self.account {
                Account::SignedIn(_) => self.tell(Intent::SignOut),
                Account::SigningIn => self.tell(Intent::CancelSignIn),
                Account::SignedOut | Account::Expired => self.tell(Intent::SignIn),
                Account::Checking | Account::Unavailable => {}
            },
            Input::Refresh => {
                if self.account == Account::Unavailable {
                    self.event(Event::Account(Account::Checking));
                }
                self.tell(Intent::Refresh)
            }
            Input::Changed(next) => self.change(*next),
            Input::Phrased => self.apply_now(true),
            Input::Placed(place) => {
                self.prefs.sky = place;
                self.push(Do::Save);
                self.give_back_keys()
            }
            Input::Stays(place) => {
                self.prefs.sky = place;
                self.push(Do::Save)
            }
            Input::Nudged => self.give_back_keys(),
            Input::Screens(screens) => self.replug(screens),
            Input::AskAgain => {
                // A new session makes the desktop's window open now. Otherwise it opens at the
                // start.
                if self.on() {
                    self.power();
                    self.power()
                }
            }
            Input::Record(mute) => {
                self.stop_choosing();
                self.push(Do::Listen(mute))
            }
            Input::Listening(mute) => {
                self.choosing = Some(Recorder::new(mute));
                self.show_choosing()
            }
            Input::Pressed(key, state, down) => self.pressed(key, state, down),
            Input::Chosen(_, Err(problem)) => {
                if let Some(choosing) = &mut self.choosing {
                    choosing.problem = problem
                }
                self.show_choosing()
            }
            Input::Chosen(which, Ok(())) => {
                self.choosing = None;
                self.push(Do::StopListening);
                // X11 has them already. Elsewhere this shows that the desktop was asked.
                self.push(Do::KeepShortcuts([which == 0, which == 1]))
            }
            Input::CancelRecord => self.stop_choosing(),
            Input::Shortcuts(keys) => {
                if self.prefs.shortcuts() != keys {
                    [self.prefs.toggle_shortcut, self.prefs.mute_shortcut] = keys;
                    self.push(Do::Save)
                }
            }
            // A key may be Skydive's too, and nothing tells us.
            Input::Add { click, .. } if self.on() && click.is_none() || self.skydives(click) => {
                self.note("ignored: Skydive clicked Add")
            }
            Input::Add { what, .. } => self.push(Do::Add(what)),
            Input::OpenConfig(file, click) => {
                if !self.skydives(click) {
                    self.push(Do::OpenConfig(file))
                }
            }
            Input::Quit(click) if self.skydives(click) => {
                self.note("ignored: Skydive clicked quit")
            }
            Input::Quit(_) => {
                self.close();
                self.tell(Intent::Quit);
                self.push(Do::Quit)
            }
        }
    }

    fn push(&mut self, what: Do) {
        self.todo.push(what)
    }
    fn tell(&mut self, intent: Intent) {
        self.push(Do::Tell(intent))
    }
    /// With `--log`, says what turned it on or off. Never anything the person said or saw.
    fn note(&mut self, what: &'static str) {
        self.push(Do::Note(what))
    }
    fn within(&self, at: Option<Instant>, time: Duration) -> bool {
        at.is_some_and(|t| self.now.duration_since(t) < time)
    }
    fn away(&self) -> bool {
        self.asleep || self.locked
    }
    fn signing_in(&self) -> bool {
        matches!(self.account, Account::SigningIn)
    }
    /// Whether the sky is on the screen at all.
    pub fn sky_shows(&self) -> bool {
        self.on() || self.prefs.show_when_off || self.signing_in()
    }
    fn asked(&self) -> Option<&Asked> {
        match &self.session.as_ref()?.activity {
            Activity::Waiting(asked) => Some(asked),
            _ => None,
        }
    }
    fn asked_mut(&mut self) -> Option<&mut Asked> {
        match &mut self.session.as_mut()?.activity {
            Activity::Waiting(asked) => Some(asked),
            _ => None,
        }
    }
    /// The type of [`crate::state`], which decides what the sky says.
    fn facts(&self) -> Facts {
        let off = Facts {
            signing_in: self.signing_in(),
            no_microphone: self.no_microphone,
            ..Facts::default()
        };
        let Some(s) = &self.session else { return off };
        Facts {
            on: true,
            connecting: matches!(s.activity, Activity::Connecting { .. }),
            asking: matches!(s.activity, Activity::Waiting(_)) || s.plan_asks,
            stopped: s.stopped.is_some(),
            talking: s.talking,
            yielding: s.yielding,
            checking: s.checking,
            busy: s.busy,
            muted: s.muted,
            ..off
        }
    }

    fn set(&mut self, activity: Activity) {
        let thinks = matches!(activity, Activity::Working(_) | Activity::Waiting(_));
        if let Some(session) = &mut self.session {
            session.activity = activity
        }
        self.push(Do::Think(thinks))
    }
    fn work(&mut self) {
        let working = self
            .session
            .as_ref()
            .is_some_and(|s| matches!(s.activity, Activity::Working(_)));
        if !working {
            self.set(Activity::Working(Escapes::default()))
        }
    }

    /// Only the person turns it off. Skydive's pointer opens the pill as it passes, so a click meant
    /// for something behind it can land on a button here. When in doubt, it turns off.
    fn skydives(&self, click: Option<Click>) -> bool {
        // X11 says whose click it was.
        self.on()
            && (self.within(self.poked, ms(2000))
                || click.is_some_and(|click| by_skydive(click, self.now)))
    }
    fn power(&mut self) {
        if !self.on() && self.away() {
            return;
        }
        self.close();
        self.snap = true;
        if self.on() {
            self.tell(Intent::Stop);
            self.reset()
        } else {
            self.dismiss_notice();
            self.session = Some(Session {
                chooses: self.screen_is_gone(),
                ..Session::new()
            });
            self.push(Do::Stay);
            self.push(Do::Think(false));
            self.tell(Intent::Start)
        }
    }
    /// It is off. Nothing that belonged to the session is left.
    fn reset(&mut self) {
        self.dismiss();
        self.push(Do::Disconnect);
        self.push(Do::Clear);
        self.rests = None;
        if self.panes.open == Pane::Entry {
            self.close()
        }
        self.session = None;
        self.sharing.restart = None;
        self.show_fresh();
        self.push(Do::Meter(0.));
        self.push(Do::Think(false));
        // A screen that came back while it was on counts from now.
        self.push(Do::GoHome);
        self.apply()
    }
    fn mute(&mut self, person: bool) {
        let Some(s) = &mut self.session else { return };
        if may_toggle(s.muted, person) {
            s.muted = !s.muted;
            (s.talking, s.level) = (false, 0.);
            let muted = s.muted;
            self.tell(Intent::Mute(muted));
            self.push(Do::Meter(0.))
        }
    }
    fn say(&mut self, text: String) {
        if let Some(s) = &mut self.session {
            s.plan_asks = false;
            s.stopped = None;
            s.task.clear()
        }
        self.push(Do::BeginRequest);
        self.tell(Intent::Say(text));
        self.work()
    }
    fn escape(&mut self, time: u32) {
        self.push(Do::NeverMind);
        if self.choosing() {
            return;
        }
        let Some(s) = &mut self.session else { return };
        let (twice, asked) = match &mut s.activity {
            Activity::Working(escapes) => (escapes.twice(time), false),
            Activity::Waiting(asked) if !self.choice_keys => (asked.escapes.twice(time), true),
            _ => return,
        };
        if !twice {
            return;
        }
        s.stopped = Some(self.now + ms(2000));
        if asked {
            self.dismiss();
            self.set(Activity::Listening)
        }
        self.tell(Intent::Halt)
    }

    fn time(&mut self) {
        let now = self.now;
        let due = |at: &mut Option<Instant>| at.take_if(|t| now >= *t).is_some();
        if let Some(choosing) = &mut self.choosing
            && choosing.settle.is_some_and(|t| now >= t)
        {
            choosing.settle();
            self.show_choosing()
        }
        if due(&mut self.panes.blurred) {
            self.push(Do::LookForKeys)
        }
        if self.notice.goes.is_some_and(|t| now >= t) {
            self.dismiss_notice()
        }
        due(&mut self.reveal);
        if matches!(self.sharing.restart, Some(Restart::Done(_, until)) if now >= until) {
            self.sharing.restart = None;
            self.show_fresh()
        }
        if let Some(session) = &mut self.session {
            due(&mut session.stopped);
        }
        if self.asked().is_some_and(|q| now >= q.until) {
            self.answer(false, false, AnswerBy::Time);
            self.trouble(Trouble::Unanswered)
        }
        if due(&mut self.rests) {
            self.push(Do::Hover(true))
        }
    }
}
