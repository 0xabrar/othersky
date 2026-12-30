//! X11, with any window manager. The X server lets every app see and do nearly everything.
use crate::*;

pub(crate) static QUIRKS: Quirks = Quirks {
    picker: Picker::Person,
    stream: Stream::Screen,
    // Every app may look at the screen. When we can't, another screen may work.
    may_refuse: false,
    replug: Replug::GoesOn,
    // One window can span all screens, so the notes and drawings need only one.
    windows: Windows::Pixels,
    // A window beside the pill takes the keyboard when it asks, and we put it back where it was.
    field: Field::InSettings(Arrival::AtOnce),
    // A window can move under a held button.
    drag: Drag::Window,
    sees: Sees::Everything,
    // Only X11 lets us hide the normal pointer, and brings it back if we crash.
    own_pointer: true,
    nudge: None,
    focused_screen: unknown,
    own_keys: None,
    repeats_commands: false,
    saver: Saver::Locks,
    mouse: Mouse::PLAIN,
    shortcuts: Shortcuts::Messages,
};
