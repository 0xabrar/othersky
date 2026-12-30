//! One sentence by the sky, and where a click on it leads.
use super::*;
use othersky_core::OffLimits;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Leads {
    Settings,
    Retry,
    /// Starting again, on another screen than the one that was unplugged.
    OtherScreen,
    SignIn,
    Nowhere,
}

pub(super) struct Notice {
    /// What a click on it does.
    pub leads: Leads,
    /// It goes then.
    pub goes: Option<Instant>,
}

impl App {
    pub(super) fn problem(&mut self, message: String, page: usize, leads: Leads) {
        self.notice.leads = leads;
        self.notice.goes = None;
        self.push(Do::Notice { message, page })
    }
    pub(super) fn dismiss_notice(&mut self) {
        self.notice.goes = None;
        self.push(Do::HideNotice)
    }
    pub(super) fn follow(&mut self, page: usize) {
        self.dismiss_notice();
        match self.notice.leads {
            Leads::SignIn => self.tell(Intent::SignIn),
            Leads::Retry | Leads::OtherScreen if !self.on() => self.power(),
            Leads::Settings => self.open(Pane::Settings, page),
            _ => {}
        }
    }
    pub(super) fn sign_in(&mut self, next: &Account) {
        if self.signing_in() {
            self.dismiss_notice();
            if matches!(next, Account::SignedIn(_)) {
                self.problem("Ready. Click the sky to start.".into(), 0, Leads::Nowhere)
            }
        }
    }
    pub(super) fn trouble(&mut self, t: Trouble) {
        let pictured = self.session.as_ref().is_some_and(|s| s.pictured);
        let (message, page, leads) = match t {
            Trouble::SignInPortBusy => (
                "Finish any other sign-in, then click to try again.".into(),
                8,
                Leads::SignIn,
            ),
            Trouble::SignInFailed => (
                "ChatGPT sign-in didn’t finish. Click to try again.".into(),
                8,
                Leads::SignIn,
            ),
            Trouble::RevocationUnconfirmed => (
                "Signed out here. Check the connection in ChatGPT settings.".into(),
                8,
                Leads::Nowhere,
            ),
            Trouble::SignInExpired => (
                "Your sign-in expired. Sign in again.".into(),
                8,
                Leads::SignIn,
            ),
            Trouble::SignIn => ("Sign in with ChatGPT to start.".into(), 8, Leads::SignIn),
            Trouble::AllowanceUsedUp => ("Allowance used up.".into(), 0, Leads::Nowhere),
            Trouble::Refused(_) | Trouble::Offline => (
                "Couldn’t connect. Click to try again.".into(),
                0,
                Leads::Retry,
            ),
            Trouble::Lost => (
                "Connection lost. Click to start again.".into(),
                0,
                Leads::Retry,
            ),
            Trouble::Quiet(n) => (
                format!(
                    "Turned off after {n} quiet minute{}.",
                    if n == 1 { "" } else { "s" }
                ),
                0,
                Leads::Nowhere,
            ),
            Trouble::Unanswered => (
                "No answer, so it didn’t go ahead.".into(),
                0,
                Leads::Nowhere,
            ),
            Trouble::PlanPaused => ("Plan paused. Type to continue.".into(), 6, Leads::Settings),
            Trouble::OffLimits(OffLimits::Terminal) => {
                ("I can’t use terminals.".into(), 0, Leads::Nowhere)
            }
            Trouble::OffLimits(OffLimits::JustYou) => {
                ("Only you can do that.".into(), 0, Leads::Nowhere)
            }
            Trouble::ScreenChanged => (
                "Screens changed. Click to share again.".into(),
                0,
                Leads::Retry,
            ),
            Trouble::Unplugged => (
                "That screen was unplugged. Click to use this one.".into(),
                0,
                Leads::OtherScreen,
            ),
            Trouble::SharingRefused => (
                "Screen sharing was refused. Turn it on to try again.".into(),
                0,
                Leads::Nowhere,
            ),
            Trouble::Screen | Trouble::Hands if self.quirks.may_refuse && !pictured => (
                "Can’t share your screen. Click to try again.".into(),
                0,
                Leads::Retry,
            ),
            Trouble::Screen => (
                "Othersky can’t see your screen. Choose a screen.".into(),
                3,
                Leads::Settings,
            ),
            Trouble::Microphone => (
                "Othersky can’t hear you. Check your microphone.".into(),
                2,
                Leads::Settings,
            ),
            Trouble::Speaker => ("Check your speaker.".into(), 4, Leads::Settings),
            Trouble::Hands => (
                "Othersky lost the mouse and keyboard.".into(),
                5,
                Leads::Settings,
            ),
            Trouble::Voice => (
                "Othersky can’t read replies aloud.".into(),
                4,
                Leads::Settings,
            ),
            Trouble::Blocked(reason) => {
                (format!("Stopped for safety. {reason}"), 0, Leads::Nowhere)
            }
        };
        self.problem(message, page, leads)
    }
}
