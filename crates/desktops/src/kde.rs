//! KDE Plasma on Wayland, tested with KWin 6.3.
use crate::*;

pub(crate) static QUIRKS: Quirks = Quirks {
    // Plasma asks too, but it takes the screen that was chosen in our settings.
    picker: Picker::Person,
    stream: Stream::Everything,
    may_refuse: true,
    replug: Replug::SharesAgain,
    windows: Windows::PerScreen,
    // KWin gives the keyboard at once to any layer that could ever want it, not on a click. So the
    // sky wants none until the field opens. KWin doesn't put it back in the app the person was in
    // either, so we remember that window and activate it again.
    field: Field::InSky(Keyboard::WhileTyping),
    // A Wayland grab measures from the window that took the press, so that one stays put.
    drag: Drag::Picture,
    sees: Sees::OurWindows,
    // The normal pointer can't be hidden, so it is the only one.
    own_pointer: false,
    nudge: None,
    // Plasma has a main screen, and says which one it is.
    focused_screen: unknown,
    // Plasma 6.3 echoes even a taken key until a fresh session reads KGlobalAccel, and still
    // reserves the last shortcut after the session is closed.
    own_keys: Some(OwnKeys::InService),
    repeats_commands: false,
    saver: Saver::Locks,
    // KWin slows movement across an output edge.
    mouse: Mouse {
        slow_at_edges: true,
        ..Mouse::PLAIN
    },
    shortcuts: Shortcuts::Keys {
        launcher: &["alt", "f2"],
        bare_desktop: &["logo", "d"],
        left: &["ctrl", "logo", "left"],
        right: &["ctrl", "logo", "right"],
    },
};
