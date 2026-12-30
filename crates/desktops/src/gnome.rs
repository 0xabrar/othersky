//! GNOME on Wayland, tested with Mutter 48.
//!
//! Mutter has no layer shell, so an app can't put a window above all others or say where it goes.
//! Our windows go through Xwayland, where they can. The screen, the mouse and the keyboard still
//! come from Wayland's portals.
use crate::*;
use x11rb::protocol::xproto::*;

pub(crate) static QUIRKS: Quirks = Quirks {
    // GNOME lets no app list the screens. Its own window asks, and has to open again for another.
    picker: Picker::Desktop("GNOME"),
    stream: Stream::Screen,
    may_refuse: true,
    replug: Replug::GoesOn,
    // Mutter may show one or two X pixels for each point, whatever the DPI is.
    windows: Windows::Xwayland,
    // Xwayland can say that our window has the focus before Mutter has moved the Wayland keyboard,
    // and the first letters would go to the app behind. Hiding the window hands the keyboard back
    // to that app, so typing and settings share one window that stays up between them. Mutter also
    // goes on sending clicks to the app behind when a window comes up under the pointer with
    // nothing to click in it.
    field: Field::InSettings(Arrival::Late(settings_have_the_keyboard)),
    // A Wayland grab measures from the window that took the press, so that one stays put.
    drag: Drag::Picture,
    sees: Sees::OurWindows,
    // The normal pointer can't be hidden, so it is the only one.
    own_pointer: false,
    nudge: None,
    focused_screen: unknown,
    // GNOME 48 answers with a sentence such as "Press <Control><Alt>a". GNOME 46 has no shortcuts in
    // its portal, and then they are custom ones in its settings.
    own_keys: Some(OwnKeys::InSettings),
    // gnome-settings-daemon 46 to 49 asks for custom shortcuts without Mutter's
    // META_KEY_BINDING_IGNORE_AUTOREPEAT.
    repeats_commands: true,
    // GNOME activates its shield before the lock delay expires and even when locking is disabled.
    saver: Saver::MayOnlyBlank,
    mouse: Mouse::PLAIN,
    shortcuts: Shortcuts::Keys {
        launcher: &["logo"],
        bare_desktop: &["ctrl", "logo", "d"],
        left: &["logo", "pageup"],
        right: &["logo", "pagedown"],
    },
};

/// Mutter names the active window on the root once it has moved the keyboard too.
fn settings_have_the_keyboard() -> bool {
    fn ask() -> Result<bool, Box<dyn std::error::Error>> {
        let (conn, screen) = x11rb::connect(None)?;
        let root = x11rb::connection::Connection::setup(&conn).roots[screen].root;
        let active = conn
            .intern_atom(false, b"_NET_ACTIVE_WINDOW")?
            .reply()?
            .atom;
        let id = conn.get_input_focus()?.reply()?.focus;
        let hint = conn
            .get_property(false, root, active, AtomEnum::WINDOW, 0, 1)?
            .reply()?;
        Ok(hint.value32().and_then(|mut ids| ids.next()) == Some(id)
            && conn
                .get_property(false, id, AtomEnum::WM_NAME, AtomEnum::ANY, 0, 32)?
                .reply()?
                .value
                == b"Othersky settings")
    }
    ask().unwrap_or(false)
}
