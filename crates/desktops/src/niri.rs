//! Niri, tested with 26.04.
use crate::*;

pub(crate) static QUIRKS: Quirks = Quirks {
    picker: Picker::Person,
    stream: Stream::Screen,
    may_refuse: true,
    replug: Replug::GoesOn,
    windows: Windows::PerScreen,
    // A second window that comes up after a click lets the first keys through to the app behind.
    field: Field::InSky(Keyboard::TakenByClicks),
    // A Wayland grab measures from the window that took the press, so that one stays put.
    drag: Drag::Picture,
    sees: Sees::OurWindows,
    // The normal pointer can't be hidden, so it is the only one.
    own_pointer: false,
    nudge: None,
    focused_screen: || name(&ask(&["niri", "msg", "-j", "focused-output"])?),
    own_keys: None,
    repeats_commands: false,
    saver: Saver::Locks,
    // A pointer without a screen works only where there is a single one.
    mouse: Mouse {
        one_per_screen: true,
        ..Mouse::PLAIN
    },
    // Its workspaces lie above each other.
    shortcuts: Shortcuts::Programs {
        left: &[&["niri", "msg", "action", "focus-workspace-up"]],
        right: &[&["niri", "msg", "action", "focus-workspace-down"]],
        answers_ok: false,
    },
};
