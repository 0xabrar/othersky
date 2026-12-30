//! A Wayland desktop we don't know. It gets what the ones with a layer shell have in common.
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
    focused_screen: unknown,
    own_keys: None,
    repeats_commands: false,
    saver: Saver::Locks,
    mouse: Mouse::PLAIN,
    shortcuts: Shortcuts::Launcher,
};
