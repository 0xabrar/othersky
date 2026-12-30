//! Session ownership and scheduling. Platform adapters live outside the loop.
mod account;
mod linux;
mod planning;
mod ports;
mod session;
mod video;
mod work;

use othersky_core::*;
use othersky_desktops::{Picker, Quirks};
use ports::*;
use session::Session;
use std::{path::PathBuf, time::Duration};
use tokio::{
    sync::mpsc::{self, UnboundedReceiver, UnboundedSender},
    time::{self, Instant},
};
use tokio_util::sync::CancellationToken;
use work::Context;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AnswerBy {
    TabOrClick,
    Typed,
    Escape,
    Time,
}

pub struct Engine {
    tx: UnboundedSender<(Intent, AnswerBy)>,
    thread: Option<std::thread::JoinHandle<()>>,
}
impl Engine {
    pub fn start(
        state_dir: PathBuf,
        options: Options,
        limits: std::sync::Arc<dyn Limits>,
        events: impl Fn(Event) + Send + Sync + 'static,
    ) -> anyhow::Result<Self> {
        let (tx, rx) = mpsc::unbounded_channel();
        let (notify, notices) = mpsc::unbounded_channel();
        // block_on owns the session thread. Capture and RTP must keep running
        // even when that thread is busy processing input or drawing an answer.
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()?;
        let (parts, account) = {
            let _guard = runtime.enter();
            let account = Box::new(account::Service::open(&state_dir, notify.clone())?);
            (linux::open(state_dir, limits, notify), account)
        };
        let thread = std::thread::Builder::new()
            .name("othersky-session".into())
            .spawn(move || {
                runtime.block_on(
                    Driver::new(parts, account, options, Box::new(events)).run(rx, notices),
                );
                runtime.shutdown_background();
            })?;
        Ok(Self {
            tx,
            thread: Some(thread),
        })
    }
    pub fn send(&self, intent: Intent) {
        let by = if matches!(intent, Intent::Answer { yes: false, .. }) {
            AnswerBy::Escape
        } else {
            AnswerBy::TabOrClick
        };
        let _ = self.tx.send((intent, by));
    }
    pub fn answer(&self, id: String, yes: bool, by: AnswerBy) {
        let _ = self.tx.send((Intent::Answer { id, yes }, by));
    }
}
impl Drop for Engine {
    fn drop(&mut self) {
        self.send(Intent::Quit);
        if let Some(thread) = self.thread.take()
            && thread.thread().id() != std::thread::current().id()
        {
            let _ = thread.join();
        }
    }
}

type Emit = Box<dyn Fn(Event) + Send + Sync>;
struct Driver {
    parts: Parts,
    account: Box<dyn Accounts>,
    emit: Emit,
    options: Options,
    muted: bool,
    session: Option<Session>,
    signals: UnboundedReceiver<(u64, Instant, Signal)>,
    login: CancellationToken,
    closing: tokio::task::JoinSet<()>,
    pending_options: Option<Options>,
    screen_restart: Option<Instant>,
    last_screen_attempt: Option<Instant>,
    /// The screen that was picked because the person chose none.
    picked: Option<Share>,
}
/// The kind of trouble for the log, without what the service wrote about it or anything about the
/// person's account.
fn kind(trouble: &Trouble) -> String {
    let all = format!("{trouble:?}");
    match trouble {
        Trouble::SignIn | Trouble::SignInExpired | Trouble::AllowanceUsedUp => "Account".into(),
        Trouble::Refused(_) | Trouble::Blocked(_) => {
            all.split('(').next().unwrap_or_default().into()
        }
        _ => all,
    }
}
impl Driver {
    fn new(parts: Parts, account: Box<dyn Accounts>, options: Options, emit: Emit) -> Self {
        Self {
            parts,
            account,
            options,
            emit,
            muted: false,
            session: None,
            signals: mpsc::unbounded_channel().1,
            login: CancellationToken::new(),
            closing: Default::default(),
            pending_options: None,
            screen_restart: None,
            last_screen_attempt: None,
            picked: None,
        }
    }
    fn start(&mut self) {
        if self.session.is_some() {
            return;
        }
        log::line(|| "session: starts, and remembers nothing from before".into());
        (self.emit)(Event::Phase(Phase::Connecting));
        let (tx, rx) = mpsc::unbounded_channel();
        self.signals = rx;
        let stop = CancellationToken::new();
        let mut inbox = Inbox {
            tx,
            portal: Default::default(),
            stop: stop.clone(),
            counter: Default::default(),
        };
        let asked = inbox.clone();
        inbox.portal = std::sync::Arc::new(
            othersky_portal::Shared::new(self.options.share.clone(), stop)
                .when_it_asks(move || asked.post(Signal::Asks)),
        );
        self.session = Some(Session::new(inbox.clone()));
        // Opening either device can put up the desktop's permission dialog.
        self.account.check_login(inbox);
    }
    fn stop(&mut self) {
        if self.screen_restart.take().is_some() {
            self.muted = false;
            (self.emit)(Event::Phase(Phase::Off));
        }
        self.last_screen_attempt = None;
        self.disconnect(false);
        if self.picked.take().is_some() {
            self.options.share = Share::Primary
        }
    }
    /// A session stays with the screen it began with, also over a new connection. Picking again
    /// could show one the person never agreed to, such as the one with the focus by then.
    fn pick(&mut self, layout: &Layout) {
        if self.options.share != Share::Primary || Quirks::current().picker != Picker::Person {
            return;
        }
        let share = Share::One(layout.screen.id.clone());
        if let Some(next) = &mut self.pending_options
            && next.share == Share::Primary
        {
            next.share = share.clone()
        }
        self.options.share = share.clone();
        self.picked = Some(share);
    }
    fn screens_changed(&mut self) {
        log::line(|| "session: a new one, since the screens changed".into());
        // Drop the old picture and all input immediately. Output events can arrive in bursts.
        if self
            .last_screen_attempt
            .is_some_and(|t| t.elapsed() < Duration::from_secs(5))
        {
            self.stop();
            (self.emit)(Event::Trouble(Trouble::ScreenChanged));
            return;
        }
        self.disconnect(true);
        (self.emit)(Event::Phase(Phase::Connecting));
        self.screen_restart = Some(Instant::now() + Duration::from_secs(1));
    }
    fn disconnect(&mut self, reconnecting: bool) {
        if let Some(s) = self.session.as_ref() {
            s.inbox.stop.cancel();
            self.active(|s, c| {
                s.work.stop(c);
                Ok(false)
            });
            self.session = None;
            if let Some(next) = self.pending_options.take() {
                self.options = next
            }
            self.signals = mpsc::unbounded_channel().1;
            self.parts.senses.stop();
            while self.closing.try_join_next().is_some() {}
            self.closing.spawn(self.parts.link.close());
            (self.emit)(Event::Task(String::new()));
            if !reconnecting {
                self.muted = false;
                (self.emit)(Event::Phase(Phase::Off));
            }
        }
    }
    fn active(&mut self, f: impl FnOnce(&mut Session, &mut Context) -> Result<bool, Trouble>) {
        let Some(s) = &mut self.session else { return };
        let inbox = s.inbox.clone();
        let mut ctx = Context {
            parts: &mut self.parts,
            account: &mut *self.account,
            emit: &self.emit,
            options: &self.options,
            inbox: &inbox,
            start: s.start,
        };
        match f(s, &mut ctx) {
            Ok(false) => {}
            Ok(true) => {
                log::line(|| "session: Skydive ended it".into());
                self.stop()
            }
            Err(Trouble::ScreenChanged) => self.screens_changed(),
            Err(t) => {
                log::line(|| format!("session: ended, {}", kind(&t)));
                self.stop();
                (self.emit)(Event::Trouble(t))
            }
        }
    }
    fn refresh(&mut self) {
        self.account.refresh();
        self.parts.senses.devices()
    }
    fn listen(&mut self) {
        self.parts
            .senses
            .listen(self.options.phrases.clone(), &self.options.microphone)
    }
    fn apply(&mut self, mut next: Options) {
        if self.screen_restart.is_some() {
            self.screen_restart = Some(Instant::now() + Duration::from_secs(1));
        }
        match &self.picked {
            Some(share) if next.share == Share::Primary => next.share = share.clone(),
            _ => self.picked = None,
        }
        let old = &self.options;
        let on = self.session.is_some();
        let same_screen = old.share == next.share;
        // The person sees these work at once, whatever Skydive is doing. It must not see or click
        // the old screen a moment longer either.
        let now = on
            && (!same_screen
                || old.thinking != next.thinking
                || old.instructions != next.instructions);
        let waits = on && !now && old.planner != next.planner;
        let listen = old.phrases != next.phrases || old.microphone != next.microphone;
        self.pending_options = None;
        if waits {
            self.pending_options = Some(next.clone());
            next.planner = old.planner;
        }
        self.options = next;
        if listen {
            self.listen()
        }
        if now {
            self.again(same_screen)
        } else if on {
            self.parts.senses.apply(&self.options)
        }
    }
    /// A new session in place of this one. Notes belong to the screen they are on.
    fn again(&mut self, keeps_notes: bool) {
        log::line(|| "session: a new one, for a setting that needs it".into());
        let halted = self.session.as_ref().is_some_and(|s| s.work.halted);
        self.disconnect(true);
        self.start();
        if let Some(s) = &mut self.session {
            s.work.halted = halted;
            s.reconnecting = keeps_notes
        }
    }
    fn reconnect_if_idle(&mut self) {
        if self
            .screen_restart
            .is_some_and(|time| Instant::now() >= time)
        {
            self.screen_restart = None;
            self.last_screen_attempt = Some(Instant::now());
            self.start();
            return;
        }
        if self.pending_options.is_some() && self.session.as_ref().is_some_and(Session::settled) {
            self.again(true)
        }
    }
    fn receive(&mut self, (seq, at, msg): (u64, Instant, Signal)) {
        if let Signal::Layout(layout) = &msg {
            self.pick(layout)
        }
        let muted = self.muted;
        self.active(|s, c| s.receive(seq, at, msg, muted, c))
    }
    fn intent(&mut self, i: Intent, by: AnswerBy) {
        // A cancellation already on the channel beats a simultaneous approval.
        if matches!(i, Intent::Answer { yes: true, .. } | Intent::Say(_))
            && self
                .session
                .as_ref()
                .is_some_and(|s| s.work.question().is_some())
        {
            for _ in 0..self.signals.len() {
                if let Ok(msg) = self.signals.try_recv() {
                    self.receive(msg)
                }
            }
            if self.session.is_none()
                || (matches!(&i,Intent::Say(s) if s.trim().eq_ignore_ascii_case("yes"))
                    && self
                        .session
                        .as_ref()
                        .is_some_and(|s| s.work.question().is_none()))
            {
                return;
            }
        }
        match i {
            Intent::Start if self.screen_restart.is_some() => {}
            Intent::Start => self.start(),
            Intent::Stop | Intent::Quit => {
                if self.session.is_some() {
                    log::line(|| "session: turned off here".into())
                }
                self.stop()
            }
            Intent::Mute(m) => {
                self.muted = m;
                self.active(|session, ctx| {
                    session.microphone(m, ctx);
                    Ok(false)
                });
                if m {
                    (self.emit)(Event::Hearing(0.))
                }
            }
            Intent::Typing(yes) => self.active(|s, c| {
                s.work.typing(yes, c)?;
                Ok(false)
            }),
            Intent::Halt => self.active(|s, c| {
                s.halt(c)?;
                Ok(false)
            }),
            Intent::Answer { id, yes } => self.active(|s, c| {
                s.work.answer(&id, yes, by, c)?;
                Ok(false)
            }),
            Intent::Say(s) if !s.trim().is_empty() => {
                self.start();
                self.active(|session, c| {
                    session.say(s, c)?;
                    Ok(false)
                })
            }
            Intent::Say(_) => {}
            Intent::Apply(next) => self.apply(*next),
            Intent::Screens(next) => {
                let same = self.picked.is_none() && self.options.share == next.share;
                if self.session.is_some() && !same {
                    self.screens_changed();
                }
                self.apply(*next);
            }
            Intent::Refresh => self.refresh(),
            Intent::SignIn => {
                self.login.cancel();
                self.login = CancellationToken::new();
                self.account.sign_in(self.login.clone())
            }
            Intent::CancelSignIn => {
                self.login.cancel();
                self.account.refresh()
            }
            Intent::SignOut => {
                self.stop();
                self.login.cancel();
                self.account.sign_out()
            }
        }
    }
    fn notice(&mut self, n: Notice) {
        match n {
            Notice::Heard(start) if self.options.phrases.is_some() => {
                (self.emit)(Event::Heard { start });
                // Only the app knows whether the desktop is locked.
                if !start {
                    self.stop()
                }
            }
            Notice::Heard(_) => {}
            Notice::Account(a) => (self.emit)(Event::Account(a)),
            Notice::Devices(d) => (self.emit)(Event::Devices(d)),
            Notice::Trouble(t) => (self.emit)(Event::Trouble(t)),
        }
    }
    async fn run(
        mut self,
        mut intents: UnboundedReceiver<(Intent, AnswerBy)>,
        mut notices: UnboundedReceiver<Notice>,
    ) {
        self.listen();
        self.refresh();
        let mut tick = time::interval(Duration::from_millis(100));
        tick.set_missed_tick_behavior(time::MissedTickBehavior::Skip);
        loop {
            tokio::select! {
                biased;
                i = intents.recv() => match i {
                    None | Some((Intent::Quit,_)) => break,
                    Some((i,by)) => self.intent(i,by),
                },
                Some(n) = notices.recv() => self.notice(n),
                _ = tick.tick() => self.active(|s,c| s.poll(c)),
                Some(msg) = self.signals.recv(), if self.session.is_some() => self.receive(msg),
            }
            self.active(|s, c| s.pump(c));
            self.reconnect_if_idle();
        }
        self.stop();
        self.login.cancel();
        self.parts.senses.listen(None, "");
        // Stop releases local devices immediately. Quit also lets the final result reach the peer.
        let _ = time::timeout(Duration::from_millis(350), async {
            while self.closing.join_next().await.is_some() {}
        })
        .await;
    }
}

#[cfg(test)]
mod tests;
