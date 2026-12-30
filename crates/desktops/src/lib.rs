//! What is odd about each desktop, by what it means for othersky. There is one short file per
//! desktop. Read it once at the start and pass it on, so a test can play any desktop. Everything
//! else goes by these answers and never by a name, except where a whole backend is chosen.
mod gnome;
mod hyprland;
mod kde;
mod niri;
mod other;
mod sway;
mod x11;

use othersky_core::Desktop;
use serde_json::Value;
use std::process::Command;

#[derive(Clone, Copy, Debug)]
pub struct Quirks {
    /// Who picks the screen that Skydive sees.
    pub picker: Picker,
    /// What the picture from the desktop's portal holds.
    pub stream: Stream,
    /// Whether the desktop can refuse us the screen. Then trying again can help.
    pub may_refuse: bool,
    /// What a session does when any screen comes, goes or changes.
    pub replug: Replug,
    /// What our windows are to the desktop, and what they count in.
    pub windows: Windows,
    /// Where the typing field lives, and how the keyboard gets there and back.
    pub field: Field,
    /// What moves while the person drags the sky.
    pub drag: Drag,
    /// How much of the person's mouse and keyboard we get to see.
    pub sees: Sees,
    /// Whether othersky's black arrow stands in for the normal one while it uses the mouse.
    pub own_pointer: bool,
    /// Makes the desktop look again at what lies under a mouse that is not moving, where it
    /// doesn't do so by itself.
    pub nudge: Option<fn()>,
    /// The name of the screen the person works on, where the desktop has no main one.
    pub focused_screen: fn() -> Option<String>,
    /// How the portal keeps the keys that turn othersky on and off and mute it, where we get them
    /// from it. What Skydive presses is in `shortcuts`.
    pub own_keys: Option<OwnKeys>,
    /// A shortcut in the desktop's settings runs its command again and again while it is held.
    pub repeats_commands: bool,
    /// What it means when the desktop's screen saver comes on.
    pub saver: Saver,
    /// What happens on the way when Skydive moves the mouse.
    pub mouse: Mouse,
    /// How Skydive gets to the launcher, the bare desktop and the workspaces beside this one.
    pub shortcuts: Shortcuts,
}

#[derive(Clone, Copy, Debug)]
pub struct Mouse {
    /// The desktop says where the mouse is at the moment we ask. Elsewhere on Wayland that comes
    /// some frames later, or never.
    pub tells_at_once: bool,
    /// A place is rounded down after it was scaled, so we have to aim just inside the pixel.
    pub rounds_down: bool,
    /// A virtual pointer belongs to one screen.
    pub one_per_screen: bool,
    /// A move onto another screen can stop short of where it was sent.
    pub slow_at_edges: bool,
}
impl Mouse {
    /// It goes where it is sent.
    pub const PLAIN: Self = Self {
        tells_at_once: false,
        rounds_down: false,
        one_per_screen: false,
        slow_at_edges: false,
    };
}

#[derive(Clone, Copy, Debug)]
pub enum Shortcuts {
    /// Messages that the window managers share.
    Messages,
    /// The desktop's own keys, by the names Skydive uses and in the order they go down.
    Keys {
        launcher: &'static [&'static str],
        bare_desktop: &'static [&'static str],
        left: &'static [&'static str],
        right: &'static [&'static str],
    },
    /// Programs that switch the workspace. The first one that works counts, because a new version
    /// can want another command. The launcher is a program too, found by trying.
    Programs {
        left: &'static [&'static [&'static str]],
        right: &'static [&'static [&'static str]],
        /// It reports success even when it did nothing, and only then doesn't answer "ok".
        answers_ok: bool,
    },
    /// Only a launcher, found by trying.
    Launcher,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Picker {
    /// The person, in our settings.
    Person,
    /// The desktop, which has this name, in a window of its own. It tells no app which screens
    /// there are, or which one was picked.
    Desktop(&'static str),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stream {
    /// The one screen that was picked, or there is no portal between us and the screen.
    Screen,
    /// All screens together, sometimes without saying where it begins. We find the chosen one in
    /// it.
    Everything,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Replug {
    /// It goes on, as long as its own screen is there.
    GoesOn,
    /// The desktop starts sharing again, so the session has to as well. The main screen may be
    /// another one by then, so it must ask for the one it had.
    SharesAgain,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Windows {
    /// Anywhere on the whole desktop, in its pixels, whatever the scale of the display is.
    Pixels,
    /// Anywhere on the whole desktop, which counts in points. They go through Xwayland, and that
    /// has a scale of its own.
    Xwayland,
    /// Each lies on one screen and can't reach onto the next. In points.
    PerScreen,
}

#[derive(Clone, Copy, Debug)]
pub enum Field {
    /// In the window of the settings.
    InSettings(Arrival),
    /// In the sky's own window.
    InSky(Keyboard),
}
impl Field {
    /// Asks whether the settings have the keyboard yet, where it comes late.
    pub fn late(self) -> Option<fn() -> bool> {
        match self {
            Self::InSettings(Arrival::Late(here)) => Some(here),
            _ => None,
        }
    }
    pub fn in_sky(self) -> bool {
        matches!(self, Self::InSky(_))
    }
    /// Whether the keyboard can go to the app behind while the person types. Sway takes it from a
    /// clicked window whenever another one of that kind comes or goes, and with the mouse.
    pub fn loses_keys(self) -> bool {
        matches!(self, Self::InSky(Keyboard::TakenByClicks))
    }
}
/// When the window of the settings has the keyboard it asked for.
#[derive(Clone, Copy, Debug)]
pub enum Arrival {
    AtOnce,
    /// Some time after the window is on the screen. This says whether it is there. The keyboard is
    /// gone again as soon as the window is hidden.
    Late(fn() -> bool),
}
/// How long the sky keeps the keyboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keyboard {
    /// Every click on the sky takes it, so it goes back after each one that isn't for typing.
    TakenByClicks,
    /// The sky takes it only when it asks, and gives it back when the field closes.
    WhileTyping,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drag {
    /// The sky's own window.
    Window,
    /// A picture of the sky in a small window. The sky's own window follows when it is let go.
    Picture,
    /// A picture of the sky, painted on windows that stay where they are, one on each screen.
    Painted,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sees {
    /// Every key, click and change of focus, and which device it came from.
    Everything,
    /// What goes to our own windows, and not whose click it was. The devices themselves say
    /// that, where we may read them.
    OurWindows,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OwnKeys {
    /// In the desktop's settings, where we can read which keys are taken. The portal describes
    /// ours in a sentence.
    InSettings,
    /// In a service that outlives our session. It says who has some keys, and has to be told when
    /// we give ours up.
    InService,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Saver {
    /// The screen is locked.
    Locks,
    /// Nothing yet, where the login session can say whether the screen is locked.
    MayOnlyBlank,
}

impl Quirks {
    pub fn current() -> &'static Self {
        Self::of(Desktop::current())
    }
    pub fn of(desktop: Desktop) -> &'static Self {
        match desktop {
            Desktop::X11 => &x11::QUIRKS,
            Desktop::Gnome => &gnome::QUIRKS,
            Desktop::Kde => &kde::QUIRKS,
            Desktop::Sway => &sway::QUIRKS,
            Desktop::Hyprland => &hyprland::QUIRKS,
            Desktop::Niri => &niri::QUIRKS,
            Desktop::Other => &other::QUIRKS,
        }
    }
}

/// Nobody knows, or nobody needs to ask.
fn unknown() -> Option<String> {
    None
}

/// Asks the desktop's own tool, which must not keep us waiting.
fn ask(command: &[&str]) -> Option<Value> {
    let output = Command::new("timeout")
        .arg("0.5")
        .args(command)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    serde_json::from_slice(&output.stdout).ok()
}

/// The one with the focus, from the list of screens that Sway and Hyprland give.
fn focused(screens: &Value) -> Option<String> {
    let screen = screens.as_array()?.iter().find(|s| s["focused"] == true)?;
    name(screen)
}
fn name(screen: &Value) -> Option<String> {
    Some(screen["name"].as_str()?.to_owned())
}

#[test]
fn finds_the_screen_with_the_focus() {
    let screens = serde_json::json!([
        {"name": "DP-1", "focused": false},
        {"name": "eDP-1", "focused": true},
    ]);
    assert_eq!(focused(&screens).as_deref(), Some("eDP-1"));
    assert_eq!(focused(&serde_json::json!([{"name": "DP-1"}])), None);
    // Niri answers with the screen itself.
    assert_eq!(name(&screens[0]).as_deref(), Some("DP-1"));
    assert_eq!(name(&Value::Null), None);
}
