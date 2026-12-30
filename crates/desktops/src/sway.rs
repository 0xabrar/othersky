//! Sway, tested with 1.10 to 1.12.
use crate::*;

pub(crate) static QUIRKS: Quirks = Quirks {
    picker: Picker::Person,
    stream: Stream::Screen,
    may_refuse: true,
    replug: Replug::GoesOn,
    windows: Windows::PerScreen,
    // A second window that comes up after a click lets the first keys through to the app behind.
    field: Field::InSky(Keyboard::TakenByClicks),
    // Sway cancels a grab when the window under it moves. A new window during a press takes the
    // keyboard away from the sky, so the ones it is painted on are there all the time.
    drag: Drag::Painted,
    sees: Sees::OurWindows,
    // The normal pointer can't be hidden, so it is the only one.
    own_pointer: false,
    nudge: None,
    focused_screen: || focused(&ask(&["swaymsg", "-r", "-t", "get_outputs"])?),
    own_keys: None,
    repeats_commands: false,
    saver: Saver::Locks,
    mouse: Mouse::PLAIN,
    shortcuts: Shortcuts::Programs {
        left: &[&["swaymsg", "-q", "workspace", "prev_on_output"]],
        right: &[&["swaymsg", "-q", "workspace", "next_on_output"]],
        answers_ok: false,
    },
};
