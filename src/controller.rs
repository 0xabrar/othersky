//! Joins what is true ([`App`]) to what is done about it: our windows, the engine, the keyboard and
//! the settings file.
#[cfg(test)]
mod tests;

use crate::{
    At, Msg,
    app::{Add, App, Click, Do, Input},
    engine::Engine,
    keys::{Keys, Login},
    settings::Settings,
    windows::{OurWindows, Ui},
};
use anyhow::Result;
use othersky_core::{Draw, Intent, log};
use othersky_hands::{Key, Physical};
use std::{
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        atomic::Ordering::Relaxed,
        mpsc::{Receiver, RecvTimeoutError},
    },
    time::{Duration, Instant},
};

struct Controller {
    app: App,
    windows: OurWindows,
    keys: Keys,
    engine: Engine,
    /// The person's mouse and keyboard themselves, where the desktop doesn't say whose click or key
    /// it was.
    devices: Option<Physical>,
    /// Opens them. A test never reads the real ones.
    read_devices: fn() -> Option<Physical>,
    /// Tells the person something without a window of ours.
    say_outside: fn(&str),
    dir: PathBuf,
    now: Instant,
    /// Since when the sky can't be drawn.
    unseen: Option<Instant>,
    /// The person turned it on, and it starts once the sky is there.
    starts: bool,
    /// It quits by then, or as soon as the settings have nothing left to save.
    leaves: Option<Instant>,
    quit: bool,
}

pub fn run(
    ui: Ui,
    rx: Receiver<Msg>,
    keys: Keys,
    prefs: Settings,
    engine: Engine,
    dir: PathBuf,
) -> Result<()> {
    let mut c = Controller::new(ui, keys, prefs, engine, dir)?;
    loop {
        c.show();
        let msg = match c.next() {
            Some(t) => rx.recv_timeout(t.saturating_duration_since(Instant::now())),
            None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        match msg {
            Ok(msg) => c.handle(msg, Instant::now())?,
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
            Err(RecvTimeoutError::Timeout) => {}
        }
        if !c.quit {
            c.tick(Instant::now())?
        }
        if c.quit {
            return Ok(());
        }
    }
}

impl Controller {
    fn new(ui: Ui, keys: Keys, prefs: Settings, engine: Engine, dir: PathBuf) -> Result<Self> {
        let quirks = ui.quirks;
        let windows = OurWindows::new(ui, &keys, &prefs.sky)?;
        let screens = windows.screens();
        engine.send(Intent::Apply(Box::new(
            prefs.options(quirks.picker, &screens),
        )));
        // The demo never says what works here.
        let choice_keys = matches!(engine, Engine::Demo(..)) && keys.tab();
        let now = Instant::now();
        Ok(Self {
            app: App::new(quirks, prefs, screens, choice_keys, now),
            windows,
            keys,
            engine,
            devices: None,
            read_devices: Physical::open,
            say_outside: desktop_message,
            dir,
            now,
            unseen: None,
            starts: false,
            leaves: None,
            quit: false,
        })
    }
    fn show(&mut self) {
        let (look, snap) = self.app.look();
        self.windows.show(look, snap, self.app.sky_shows())
    }
    /// When [`Self::tick`] next has something to do.
    fn next(&self) -> Option<Instant> {
        // The devices, and the window of a question, have to be asked.
        let watching = self.devices.is_some() || self.app.asking() || self.starts;
        let soon = watching.then(|| Instant::now() + Duration::from_millis(25));
        let unproven =
            self.unseen.is_some() || self.app.sky_shows() && !self.windows.sky_is_there();
        let later = unproven.then(|| Instant::now() + Duration::from_millis(500));
        let times = self.app.next().into_iter().chain(self.leaves);
        times.chain(soon).chain(later).min()
    }
    fn tick(&mut self, now: Instant) -> Result<()> {
        self.now = now;
        if self.leaves.is_some_and(|t| now >= t) {
            self.leave();
            return Ok(());
        }
        let presses = self.devices.as_mut().map_or(vec![], |d| d.presses());
        for key in presses {
            if let Key::Escape(t) = key {
                self.give(Input::Escape(t))?
            }
        }
        if self.windows.ui.note.availability() == rune::Availability::Unavailable {
            self.give(Input::Lost)?
        }
        self.look_for_the_sky()?;
        self.give(Input::Time)
    }
    /// It can take a moment to come back after the graphics driver restarts.
    fn look_for_the_sky(&mut self) -> Result<()> {
        let Some(why) = self.windows.unseen() else {
            self.unseen = None;
            if self.starts && self.windows.sky_is_there() {
                self.starts = false;
                self.engine.send(Intent::Start)
            }
            return Ok(());
        };
        let since = *self.unseen.get_or_insert(self.now);
        if self.leaves.is_some() || self.now.duration_since(since) < Duration::from_secs(2) {
            return self.give(Input::Unseen { for_good: false });
        }
        eprintln!("Othersky can't draw on this screen: {why}");
        (self.say_outside)("Othersky can’t draw on this computer, so it quit. It needs Vulkan.");
        self.give(Input::Unseen { for_good: true })
    }
    fn tell(&mut self, intent: Intent) {
        match intent {
            Intent::Start if !self.windows.sky_is_there() => self.starts = true,
            Intent::Stop if std::mem::take(&mut self.starts) => {}
            intent => self.engine.send(intent),
        }
    }

    /// Adds what only this moment can tell, such as who clicked.
    fn handle(&mut self, msg: Msg, now: Instant) -> Result<()> {
        self.now = now;
        let input = match msg {
            Msg::Settled => {
                if self.leaves.is_some() {
                    self.leave()
                }
                return Ok(());
            }
            Msg::Event(event) => Input::Event(event),
            Msg::Power(at) => Input::Power(self.click(at, OurWindows::sky_window)),
            Msg::Quit(at) => Input::Quit(self.click(at, OurWindows::sky_window)),
            Msg::Add(at) => Input::Add {
                what: Add::Shortcuts,
                click: self.click(at, OurWindows::settings_window),
            },
            Msg::AddLogin(at) => Input::Add {
                what: Add::Login,
                click: self.click(at, OurWindows::settings_window),
            },
            Msg::OpenConfig(file, at) => {
                Input::OpenConfig(file, self.click(at, OurWindows::settings_window))
            }
            Msg::Mute => Input::Mute {
                press: self.last_press(),
            },
            Msg::Confirm(id, down) => Input::Confirm {
                id,
                down,
                press: self.last_press(),
                up: self.question_up(),
            },
            Msg::ChoiceKey(yes) => Input::ChoiceKey {
                yes,
                up: self.question_up(),
            },
            Msg::Say(text) => Input::Say {
                text,
                up: self.question_up(),
            },
            Msg::Toggle => Input::Toggle,
            Msg::ToggleMute => Input::ToggleMute { person: true },
            Msg::Used { which: 0, .. } => {
                note("shortcut");
                Input::Toggle
            }
            Msg::Used { person, .. } => Input::ToggleMute { person },
            Msg::Click(person) => Input::Clicked { person },
            Msg::Mouse(person) => Input::Mouse(person),
            Msg::Escape(time) => Input::Escape(time),
            Msg::Away(away) => Input::Away(away),
            Msg::Shown(id, bounds) => Input::Shown(id, bounds),
            Msg::Gone => Input::Faded,
            Msg::Arrived(n) => Input::Arrived(n),
            Msg::Account => Input::Account,
            Msg::Refresh => Input::Refresh,
            Msg::Problem(message, page) => Input::Problem(message, page),
            Msg::Help(page) => Input::Help(page),
            Msg::NoticeHover(over) => Input::NoticeHover(over),
            Msg::Blur => Input::Blur,
            Msg::Focus => Input::Focus,
            Msg::Type => Input::Type,
            Msg::Panel => Input::Settings,
            Msg::Close => Input::Close,
            Msg::Again => Input::Again,
            Msg::Record(mute) => Input::Record(mute),
            Msg::Cancel => Input::CancelRecord,
            Msg::Pressed(key, state, down) => Input::Pressed(key, state, down),
            Msg::Shortcuts(asked, states) => {
                let new = self.keys.shortcuts.shown.answer(&asked, states);
                return self.keep_shortcuts(new);
            }
            Msg::Login(state) => {
                self.windows.show_login(state);
                return Ok(());
            }
            Msg::Save(next) => {
                if next.open_at_login != self.app.prefs.open_at_login {
                    if next.autostart(&self.dir).is_err() {
                        self.windows
                            .ui
                            .panel
                            .update(|s, _| s.prefs.open_at_login = !s.prefs.open_at_login);
                        return self
                            .give(Input::Problem("Couldn’t change startup settings".into(), 8));
                    }
                    self.keys.shortcuts.login(if next.open_at_login {
                        Login::Look
                    } else {
                        Login::Remove
                    })
                }
                Input::Changed(next)
            }
            Msg::Phrased => Input::Phrased,
            Msg::OtherScreen => {
                if othersky_portal::forget().is_ok() {
                    Input::AskAgain
                } else {
                    not_saved()
                }
            }
            Msg::Screens => {
                if !self.windows.replugged(&self.keys, self.app.on())? {
                    return Ok(());
                }
                Input::Screens(self.windows.screens())
            }
            Msg::Grab(local) => {
                self.windows.grab(&self.keys, local)?;
                if !self.windows.gives_way(false) {
                    return Ok(());
                }
                Input::GiveWay
            }
            Msg::Drag(done, local) => {
                if self.windows.gives_way(true) {
                    self.give(Input::GiveWay)?
                }
                if !done {
                    return self.windows.drag(&self.keys, local);
                }
                Input::Placed(self.windows.drop(&self.keys, local)?)
            }
            Msg::Nudge => {
                self.windows.nudge();
                // The desktop can give the sky the keyboard again when it looks.
                Input::Nudged
            }
        };
        self.give(input)
    }
    fn give(&mut self, input: Input) -> Result<()> {
        for what in self.app.handle(input, self.now) {
            self.perform(what)?
        }
        Ok(())
    }

    /// Who clicked there. None for a key.
    fn click(&mut self, at: At, window: fn(&OurWindows) -> [f32; 2]) -> Option<Click> {
        let at = at?;
        Some(Click {
            skydive: self.windows.pressed(window(&self.windows), at),
            person: self.last_press(),
        })
    }
    /// The person's last press, once. None where no device can be read.
    fn last_press(&mut self) -> Option<Option<Instant>> {
        self.devices.as_mut().map(|d| d.take_left())
    }
    /// The question is really on the screen.
    fn question_up(&self) -> bool {
        self.windows.ui.note.availability() == rune::Availability::Available
    }

    fn perform(&mut self, what: Do) -> Result<()> {
        match what {
            Do::Tell(intent) => self.tell(intent),
            Do::Answer { id, yes, by } => match &self.engine {
                Engine::Real(engine) => engine.answer(id, yes, by),
                Engine::Demo(..) => self.engine.send(Intent::Answer { id, yes }),
            },
            Do::Layout(layout) => self.windows.layout(layout),
            Do::Think(on) => self.windows.pointer(|p| p.think(on)),
            Do::Aim { to, ms } => self.windows.point(to, |p, at| p.target(at, ms)),
            Do::Follow(at) => self.windows.point(at, |p, at| p.follow(at)),
            Do::Leave => self.windows.pointer(|p| p.leave()),
            Do::Disconnect => {
                self.windows.disconnect();
                self.devices = None
            }
            Do::Clear => {
                self.windows.clear_ink();
                self.windows.clear_typed();
                self.keys.watch.notes.store(false, Relaxed)
            }
            Do::GoHome => self.windows.go_home(),
            Do::Stay => {
                if let Some(place) = self.windows.stay() {
                    self.give(Input::Stays(place))?
                }
            }
            Do::ChosenScreen(id) => self
                .windows
                .ui
                .panel
                .update(move |s, _| s.prefs.screens = vec![id]),
            Do::WatchDevices => self.devices = (self.read_devices)(),
            Do::Meter(level) => self.windows.ui.panel.update(move |s, _| {
                if !s.demo {
                    s.meter = Some(level)
                }
            }),
            Do::Account(account) => self
                .windows
                .ui
                .panel
                .update(move |s, _| s.account = account),
            Do::Devices(devices) => self
                .windows
                .ui
                .panel
                .update(move |s, _| s.devices = devices),
            Do::Draw(draw) => {
                let notes = !matches!(draw, Draw::Clear);
                self.keys.watch.notes.store(notes, Relaxed);
                self.windows.draw(move |s| s.draw(&draw))
            }
            Do::BeginRequest => self.windows.ui.ink.update(|s, tx| {
                s.begin_request();
                s.plan(None);
                tx.animated()
            }),
            Do::PlanQuestion(question) => self.windows.draw(move |s| s.plan(question)),
            Do::Resize(size) => self.windows.ui.ink.update(move |s, _| s.resize(size)),
            Do::Ask { question, keys } => {
                self.keys.watch.question.store(true, Relaxed);
                if keys {
                    self.keys.question(true)
                }
                log::line(|| {
                    let [title, detail] = [&question.title, &question.detail];
                    let [title, detail] = [title, detail].map(|s| s.chars().count());
                    format!("question: {title} letters, and {detail} more we leave out")
                });
                self.windows.ask(question, keys, self.app.prefs.reply_size)
            }
            Do::QuestionAt(bounds) => self.windows.ui.privacy.question(Some(bounds)),
            Do::PutAway { yes, keys } => {
                self.windows.put_away(yes);
                if keys {
                    self.keys.question(false)
                }
                self.keys.watch.question.store(false, Relaxed)
            }
            Do::TakeDown => crate::curtain::close(&self.windows.ui.note),
            Do::Notice { message, page } => self.windows.notice(message, page),
            Do::HideNotice => self.windows.hide_notice(),
            Do::Open {
                from,
                to,
                page,
                answering,
                on,
                sees,
            } => {
                self.windows.ui.panel.update(move |s, _| s.sees = sees);
                let prefs = &self.app.prefs;
                self.windows
                    .open(&self.keys, [from, to], page, prefs, answering, on)
            }
            Do::ClosePane(from) => self.windows.close(&self.keys, from),
            Do::Fresh(fresh) => self.windows.ui.panel.update(move |s, _| s.fresh = fresh),
            Do::GiveBackKeys => self.windows.give_back_keys(),
            Do::LookForKeys => {
                if !self.windows.have_keys(&self.keys) {
                    self.give(Input::Elsewhere)?
                }
            }
            Do::LookAtLogin => self.keys.shortcuts.login(Login::Look),
            Do::Rearrange { show_sky } => self.windows.rearrange(show_sky),
            Do::Hover(false) => self.windows.hover([-1.; 2]),
            Do::Hover(true) => {
                if let Some(at) = self.keys.pointer()? {
                    self.windows.hover(at)
                }
            }
            Do::NeverMind => self.windows.ui.sky.update(crate::sky::Sky::never_mind),
            Do::Save => {
                if self.app.prefs.save(&self.dir).is_err() {
                    self.give(not_saved())?
                }
            }
            Do::Listen(mute) => self.give(if self.listen(true) {
                Input::Listening(mute)
            } else {
                Input::Problem("Keyboard busy. Try again.".into(), 1)
            })?,
            Do::StopListening => {
                self.listen(false);
            }
            Do::Recording(recorder) => self.windows.show_recording(recorder),
            Do::ShowShortcuts(new) => self.show_shortcuts(new),
            Do::KeepShortcuts(new) => self.keep_shortcuts(new)?,
            Do::SettleShortcuts => {
                self.keys.shortcuts.shown.settle();
                self.show_shortcuts([false; 2])
            }
            Do::Choose(which, keys) => {
                let chosen = self
                    .keys
                    .shortcuts
                    .choose(which, &keys)
                    .map_err(|e| e.to_string());
                self.give(Input::Chosen(which, chosen))?
            }
            Do::Add(Add::Shortcuts) => self.keys.shortcuts.add(),
            Do::Add(Add::Login) => self.keys.shortcuts.login(Login::Add),
            Do::OpenConfig(file) => self.open_config(file),
            Do::Note(what) => note(what),
            Do::Quit => {
                // What the person wrote in the settings is only saved as they close.
                self.leaves = Some(self.now + Duration::from_millis(500));
                self.windows.ui.panel.update(|s, _| {
                    let _ = s.bus.send(Msg::Settled);
                })
            }
        }
        Ok(())
    }

    fn leave(&mut self) {
        self.quit = true;
        self.windows.ui.app.quit()
    }
    fn listen(&self, on: bool) -> bool {
        self.windows.hold_shortcuts(on);
        self.keys.record(on).is_ok()
    }
    fn show_shortcuts(&self, new: [bool; 2]) {
        self.windows
            .show_shortcuts(&self.keys, self.app.choosing(), new)
    }
    /// What the desktop confirmed is shown and saved. `new` are the rows whose keys were just taken.
    fn keep_shortcuts(&mut self, new: [bool; 2]) -> Result<()> {
        self.show_shortcuts(new);
        let keys = self.keys.shortcuts.shown.keys();
        if self.app.prefs.shortcuts() == keys {
            return Ok(());
        }
        self.give(Input::Shortcuts(keys))?;
        let prefs = self.app.prefs.clone();
        self.windows.ui.panel.update(move |s, _| s.prefs = prefs);
        Ok(())
    }
    fn open_config(&self, file: PathBuf) {
        let panel = self.windows.ui.panel.clone();
        std::thread::spawn(move || {
            if !open_file(&file) {
                panel.update(move |s, _| s.open_failed(&file));
            }
        });
    }
}

/// A message from the desktop itself. One of the two is on nearly every desktop.
pub fn desktop_message(text: &str) {
    let quiet = |command: &mut Command| {
        command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    };
    let sent = quiet(Command::new("notify-send").args(["-a", "Othersky", "Othersky", text]));
    if !sent {
        let to = "org.freedesktop.Notifications";
        quiet(
            Command::new("gdbus")
                .args(["call", "--session", "-d", to, "-m"])
                .arg(format!("{to}.Notify"))
                .args(["-o", "/org/freedesktop/Notifications"])
                .args([
                    "--", "Othersky", "0", "", "Othersky", text, "[]", "{}", "-1",
                ]),
        );
    }
}

fn not_saved() -> Input {
    Input::Problem("Couldn’t save your settings".into(), 0)
}
fn open_file(file: &Path) -> bool {
    Command::new("xdg-open")
        .env_remove("RUNE_UNIX_BACKEND")
        .arg(file)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

/// With `--log`, says what turned it on or off. Never anything the person said or saw.
fn note(what: &str) {
    log::line(|| what.into())
}
