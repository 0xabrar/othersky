//! Hyprland, tested with 0.57.
use crate::*;

pub(crate) static QUIRKS: Quirks = Quirks {
    picker: Picker::Person,
    stream: Stream::Screen,
    may_refuse: true,
    replug: Replug::GoesOn,
    windows: Windows::PerScreen,
    // A second window that comes up after a click lets the first keys through to the app behind.
    field: Field::InSky(Keyboard::TakenByClicks),
    // Hyprland can miss a frame while a small window moves from one screen to the next.
    drag: Drag::Painted,
    sees: Sees::OurWindows,
    // The normal pointer can't be hidden, so it is the only one.
    own_pointer: false,
    // It doesn't look at what is under a still pointer after a drop, or after the keyboard went
    // to another window.
    nudge: Some(nudge),
    focused_screen: || focused(&ask(&["hyprctl", "-j", "monitors"])?),
    // Hyprland's portal answers too, but leaves the keys to its config.
    own_keys: None,
    repeats_commands: false,
    saver: Saver::Locks,
    mouse: Mouse {
        // It sends cursor events on monitor commit, often a frame after sync. Its IPC answers at
        // once.
        tells_at_once: true,
        // It floors normalized coordinates.
        rounds_down: true,
        ..Mouse::PLAIN
    },
    shortcuts: Shortcuts::Programs {
        // It takes Lua since its config does. Older versions know only the second one.
        left: &[
            &["hyprctl", "dispatch", r#"hl.dsp.focus({workspace="m-1"})"#],
            &["hyprctl", "dispatch", "workspace", "m-1"],
        ],
        right: &[
            &["hyprctl", "dispatch", r#"hl.dsp.focus({workspace="m+1"})"#],
            &["hyprctl", "dispatch", "workspace", "m+1"],
        ],
        answers_ok: true,
    },
};

/// Moves the pointer to where it already is. Older versions know another command, and report
/// success for one they don't know.
fn nudge() {
    if let Ok(reply) = Command::new("hyprctl")
        .args(["dispatch", "hl.dsp.cursor.move(hl.get_cursor_pos())"])
        .output()
        && reply.stdout.starts_with(b"Invalid dispatcher")
        && let Some(at) = ask(&["hyprctl", "-j", "cursorpos"])
        && let (Some(x), Some(y)) = (at["x"].as_i64(), at["y"].as_i64())
    {
        let _ = Command::new("hyprctl")
            .args(["dispatch", "movecursor", &x.to_string(), &y.to_string()])
            .output();
    }
}
