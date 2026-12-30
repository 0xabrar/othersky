//! The mouse and keyboard, for the session's hands thread. Every call blocks.
//!
//! `Hands` is the same on every desktop. A backend does the work, and whatever it is, three things
//! hold: nothing is sent while `go` is false or `Limits` says no, the person's own mouse always
//! wins, and an error leaves nothing held down.
mod borrow;
mod launcher;
mod names;
mod path;
mod physical;
pub use othersky_windows::{KwinFocus, kwin_focus};
pub use physical::{Key, Physical};
mod portal;
mod roam;
mod rules;
mod trail;
mod wlr;
mod x11;

use anyhow::{Result, bail, ensure};
use othersky_core::{Abilities, Action, Desktop, Event, Layout, Limits, OffLimits, Pace};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
pub use x11::{RealKeys, physical_button, release_leftovers};

#[derive(Debug, Clone, Copy)]
pub struct Landing {
    pub pointer: [f32; 2],
}

#[derive(Debug)]
pub enum Miss {
    OffLimits(OffLimits),
    Stopped,
    Failed(anyhow::Error),
}
impl Miss {
    /// What went wrong, for whoever asked. A stop explains any error that came with it.
    fn from(error: anyhow::Error, go: &AtomicBool) -> Self {
        if !go.load(Ordering::Acquire) {
            Self::Stopped
        } else if let Some(denied) = error.downcast_ref::<Denied>() {
            Self::OffLimits(denied.0)
        } else {
            Self::Failed(error)
        }
    }
}
impl std::fmt::Display for Miss {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::OffLimits(OffLimits::Terminal) => "Terminal input is blocked",
            Self::OffLimits(OffLimits::JustYou) => "Only the person may do this",
            Self::Stopped => "Input stopped",
            Self::Failed(_) => "Input failed",
        })
    }
}
impl std::error::Error for Miss {}

#[derive(Debug)]
struct Denied(OffLimits);
impl std::fmt::Display for Denied {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Input is off limits")
    }
}
impl std::error::Error for Denied {}
fn denied(why: OffLimits) -> anyhow::Error {
    Denied(why).into()
}

/// Best effort: only an app we know to be a terminal is refused. No answer lets the action through,
/// or ordinary clicks would fail whenever the compositor is busy or can't tell.
fn check_target(
    limits: &dyn Limits,
    windows: &mut Option<Box<dyn othersky_windows::Windows>>,
    terminals: &othersky_windows::Terminals,
    point: Option<[i32; 2]>,
) -> Result<()> {
    use othersky_windows::Target;
    // Compositors list only ordinary windows, so ours would look like the one below.
    if point.is_some_and(|at| limits.settings_at(at)) {
        return Ok(());
    }
    let Some(windows) = windows else {
        return Ok(());
    };
    let target = match point {
        Some(at) => windows.at(at),
        None => windows.focused(),
    };
    match target {
        Target::App(app) if terminals.has(&app) => Err(denied(OffLimits::Terminal)),
        _ => Ok(()),
    }
}

#[cfg(test)]
#[test]
fn only_a_known_terminal_is_refused() {
    use othersky_windows::{Target, Terminals, Windows};
    struct Card;
    impl Limits for Card {
        fn private_at(&self, _: [i32; 2]) -> bool {
            false
        }
        fn private_keys(&self) -> bool {
            false
        }
        fn settings_at(&self, at: [i32; 2]) -> bool {
            at == [9, 9]
        }
    }
    struct Says(Target);
    impl Windows for Says {
        fn focused(&mut self) -> Target {
            self.0.clone()
        }
        fn at(&mut self, _: [i32; 2]) -> Target {
            self.0.clone()
        }
    }
    let terminals = Terminals::installed();
    let check = |says: Option<Target>, point| {
        let mut windows = says.map(|t| Box::new(Says(t)) as Box<dyn Windows>);
        check_target(&Card, &mut windows, &terminals, point).is_ok()
    };
    for point in [None, Some([1, 2])] {
        assert!(check(None, point));
        assert!(check(Some(Target::Unknown), point));
        assert!(check(Some(Target::Nothing), point));
        assert!(check(
            Some(Target::App("org.gnome.TextEditor".into())),
            point
        ));
        assert!(!check(Some(Target::App("kitty".into())), point));
    }
    // Our own settings can lie over a terminal.
    assert!(check(Some(Target::App("kitty".into())), Some([9, 9])));
}

/// When the person last used their own mouse or keyboard.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Person {
    pub moved: Option<Instant>,
    pub acted: Option<Instant>,
}

type Notify = Box<dyn Fn(Event) + Send>;

trait Backend: Send {
    /// What works, now that it is open.
    fn abilities(&self) -> Abilities;
    /// Told where the pointer goes, and whose it is.
    fn on_pointer(&mut self, notify: Notify);
    /// Called every 20 ms between actions. Gives the mouse back if the person took it.
    fn person(&mut self) -> Person;
    fn run(
        &mut self,
        action: &Action,
        layout: &Layout,
        pace: Pace,
        go: &AtomicBool,
    ) -> Result<Landing, Miss>;
    /// The modifiers that are held, by the names `wire` sends.
    fn held(&self) -> Vec<String>;
    /// Release held inputs without changing who owns the pointer.
    fn let_go(&mut self);
}

/// Dropping it releases everything and brings the normal cursor back.
pub struct Hands(Box<dyn Backend>);
impl Hands {
    pub fn open(limits: Arc<dyn Limits>) -> Result<Self> {
        Self::open_shared(limits, &othersky_portal::Shared::default())
    }
    pub fn open_shared(limits: Arc<dyn Limits>, portal: &othersky_portal::Shared) -> Result<Self> {
        let desktop = Desktop::current();
        Ok(Self(match desktop {
            Desktop::X11 => Box::new(x11::open(limits)?),
            Desktop::Hyprland | Desktop::Niri | Desktop::Sway | Desktop::Other => {
                Box::new(wlr::open(desktop, limits)?)
            }
            Desktop::Gnome | Desktop::Kde => {
                Box::new(portal::open(desktop, limits, portal.open()?)?)
            }
        }))
    }
    pub fn abilities(&self) -> Abilities {
        self.0.abilities()
    }
    pub fn on_pointer(&mut self, notify: impl Fn(Event) + Send + 'static) {
        self.0.on_pointer(Box::new(notify))
    }
    pub fn person(&mut self) -> Person {
        self.0.person()
    }
    pub fn run(
        &mut self,
        action: &Action,
        layout: &Layout,
        pace: Pace,
        go: &AtomicBool,
    ) -> Result<Landing, Miss> {
        self.0.run(action, layout, pace, go)
    }
    pub fn held(&self) -> Vec<String> {
        self.0.held()
    }
    pub fn let_go(&mut self) {
        self.0.let_go()
    }
}

fn check(go: &AtomicBool) -> Result<()> {
    ensure!(go.load(Ordering::Acquire), "Input stopped");
    Ok(())
}

fn wait(duration: Duration, go: &AtomicBool) -> Result<()> {
    let start = Instant::now();
    loop {
        check(go)?;
        let remaining = duration.saturating_sub(start.elapsed());
        if remaining.is_zero() {
            return Ok(());
        }
        thread::sleep(remaining.min(Duration::from_millis(5)));
    }
}
