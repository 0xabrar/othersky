//! Which screen Skydive sees, and the options that go to the engine with it.
use super::*;

/// A setting that Skydive only learns about at the start of a session.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Topic {
    Screen,
    Thinking,
    Instructions,
}
/// What the settings say about it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Fresh {
    /// It is off, so a change counts from the next start.
    #[default]
    Off,
    On,
    Restarting,
    /// The new session is there, and has it.
    Has(Topic),
}
/// How far the new session is that the last change asked for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Restart {
    /// The engine doesn't know yet, so what it still says is about the old session.
    Asked(Topic),
    Connecting(Topic),
    /// It is said until then.
    Done(Topic, Instant),
}

pub(super) struct Sharing {
    /// All there are.
    pub screens: Vec<Screen>,
    /// The one Skydive sees, or saw last. Empty where the desktop picks it.
    pub seen: Option<String>,
    /// What this session started with. Plugging in another screen doesn't change it.
    pub share: Share,
    /// The options the engine has.
    pub sent: Options,
    pub restart: Option<Restart>,
}

impl App {
    pub(super) fn options(&mut self) -> Options {
        let mut options = self
            .prefs
            .options(self.quirks.picker, &self.sharing.screens);
        if self.on() {
            options.share = self.sharing.share.clone()
        } else {
            self.sharing.share = options.share.clone()
        }
        options
    }
    pub(super) fn apply(&mut self) {
        let options = self.options();
        self.send(options)
    }
    fn send(&mut self, options: Options) {
        let sent = &self.sharing.sent;
        // The engine picked a screen when the person had chosen none. Choosing that one changes
        // nothing.
        let pictured = self.session.as_ref().is_some_and(|s| s.pictured);
        let seen = self.sharing.seen.clone().map(Share::One);
        let picked =
            pictured && sent.share == Share::Primary && seen.as_ref() == Some(&options.share);
        let topic = if options.share != sent.share && !picked {
            Some(Topic::Screen)
        } else if options.thinking != sent.thinking {
            Some(Topic::Thinking)
        } else if options.instructions != sent.instructions {
            Some(Topic::Instructions)
        } else {
            None
        };
        self.sharing.sent = options.clone();
        if let Some(topic) = topic.filter(|_| self.on()) {
            self.sharing.restart = Some(Restart::Asked(topic));
            self.show_fresh()
        }
        self.tell(Intent::Apply(Box::new(options)))
    }
    pub(super) fn show_fresh(&mut self) {
        self.push(Do::Fresh(match self.sharing.restart {
            _ if !self.on() => Fresh::Off,
            None => Fresh::On,
            Some(Restart::Asked(_) | Restart::Connecting(_)) => Fresh::Restarting,
            Some(Restart::Done(topic, _)) => Fresh::Has(topic),
        }))
    }
    /// Sends what the person changed, also while the settings are open. Only the planner waits until
    /// they close. So do phrases, until the person has `finished` typing them.
    pub(super) fn apply_now(&mut self, finished: bool) {
        let sent = &self.sharing.sent;
        let mut next = Options {
            share: self.sharing.share.clone(),
            planner: sent.planner,
            ..self
                .prefs
                .options(self.quirks.picker, &self.sharing.screens)
        };
        if !finished && next.phrases.is_some() && sent.phrases.is_some() {
            next.phrases = sent.phrases.clone()
        }
        if next != *sent {
            self.send(next)
        }
    }
    /// The settings have closed.
    pub(super) fn apply_rest(&mut self) {
        let options = self.options();
        if options != self.sharing.sent {
            self.send(options)
        }
    }
    pub(super) fn change(&mut self, mut next: Settings) {
        next.sky = self.prefs.sky.clone();
        [next.toggle_shortcut, next.mute_shortcut] = self.prefs.shortcuts();
        let [then, now] =
            [&next, &self.prefs].map(|p| p.options(self.quirks.picker, &self.sharing.screens));
        if then.share != now.share {
            self.sharing.share = then.share
        }
        if next.reply_size != self.prefs.reply_size {
            self.push(Do::Resize(next.reply_size))
        }
        self.prefs = next;
        self.push(Do::Save);
        self.apply_now(false)
    }
    /// Whether Skydive has to start on another screen than the one it saw last, or the one the
    /// person chose. Where the desktop picks the screen, nobody knows.
    pub(super) fn screen_is_gone(&self) -> bool {
        let here = |id: &str| self.sharing.screens.iter().any(|s| s.id == id);
        let chosen = !self.prefs.screens.is_empty() && self.prefs.chosen(here).is_none();
        self.quirks.picker == Picker::Person && (chosen || !self.seen_is_here())
    }
    /// The settings have to say what is true, and the old screen doesn't count when it comes back.
    pub(super) fn choose(&mut self, screen: String) {
        self.prefs.screens = vec![screen.clone()];
        self.push(Do::Save);
        self.push(Do::ChosenScreen(screen))
    }
    /// Whether the screen Skydive sees, or saw last, is connected.
    pub(super) fn seen_is_here(&self) -> bool {
        self.sharing
            .seen
            .as_ref()
            .is_none_or(|id| self.sharing.screens.iter().any(|s| s.id == *id))
    }
    pub(super) fn replug(&mut self, screens: Vec<Screen>) {
        self.sharing.screens = screens;
        self.close();
        self.push(Do::Rearrange {
            show_sky: self.sky_shows(),
        });
        // A sharing error can arrive before the removed output disappears from the UI.
        if self.on() && !self.seen_is_here() {
            self.note("its screen was unplugged");
            self.power();
            self.trouble(Trouble::Unplugged);
            return;
        }
        if self.notice.leads == Leads::OtherScreen && self.seen_is_here() {
            self.dismiss_notice();
            self.notice.leads = Leads::Nowhere
        }
        match self.quirks.replug {
            Replug::GoesOn => self.apply(),
            Replug::SharesAgain => {
                if self.on()
                    && let Some(id) = &self.sharing.seen
                {
                    self.sharing.share = Share::One(id.clone())
                }
                let options = self.options();
                self.sharing.sent = options.clone();
                self.tell(Intent::Screens(Box::new(options)))
            }
        }
    }
}
