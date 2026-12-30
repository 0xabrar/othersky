//! The settings and the typing field. One of them is open at a time.
use super::*;

/// What is open beside the sky.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pane {
    Closed,
    Settings,
    /// The typing field.
    Entry,
}

pub(super) struct Panes {
    pub open: Pane,
    /// The keyboard left what is open. If it isn't back by then, that closes.
    pub blurred: Option<Instant>,
    /// When the settings closed like that.
    pub left: Option<Instant>,
}

impl App {
    pub(super) fn open(&mut self, to: Pane, page: usize) {
        self.dismiss_notice();
        self.stop_choosing();
        let from = self.leave_pane();
        self.panes.open = to;
        self.push(Do::Open {
            from,
            to,
            page,
            answering: self.session.as_ref().is_some_and(|s| s.plan_asks),
            on: self.on(),
            sees: self.sharing.seen.clone().filter(|_| self.on()),
        });
        if to == Pane::Entry && self.quirks.field.loses_keys() {
            self.tell(Intent::Typing(true))
        }
        if to == Pane::Settings {
            self.show_fresh();
            self.tell(Intent::Refresh);
            if self.prefs.open_at_login {
                self.push(Do::LookAtLogin)
            }
        }
    }
    pub(super) fn close(&mut self) {
        self.stop_choosing();
        let from = self.leave_pane();
        if from != Pane::Closed {
            self.push(Do::ClosePane(from))
        }
    }
    pub(super) fn leave_pane(&mut self) -> Pane {
        let from = std::mem::replace(&mut self.panes.open, Pane::Closed);
        if from == Pane::Settings {
            self.push(Do::SettleShortcuts)
        }
        if from == Pane::Entry && self.quirks.field.loses_keys() {
            self.tell(Intent::Typing(false))
        }
        if from == Pane::Settings {
            self.apply_rest()
        }
        from
    }
    /// The typing field needs the keyboard as long as it's open.
    pub(super) fn give_back_keys(&mut self) {
        if self.panes.open != Pane::Entry {
            self.push(Do::GiveBackKeys)
        }
    }
}
