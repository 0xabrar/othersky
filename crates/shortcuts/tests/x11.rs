//! What X11's own shortcuts do, with real presses. Run it with private.sh.
use othersky_desktops::Quirks;
use othersky_shortcuts::{Answer, Global, State};
use std::{
    sync::mpsc::{Receiver, channel},
    time::Duration,
};
use x11rb::{
    connection::Connection,
    protocol::{xproto::*, xtest},
    rust_connection::RustConnection,
};
use xkeysym::key;

/// Presses on the outer screen come from a real keyboard here. Presses on our own come from a
/// program, as Skydive's do.
struct Keyboard {
    conn: RustConnection,
    root: u32,
}
impl Keyboard {
    fn open(display: &str) -> Self {
        let (conn, n) = x11rb::connect(Some(display)).unwrap();
        let root = conn.setup().roots[n].root;
        Self { conn, root }
    }
    fn code(&self, sym: u32) -> u8 {
        let (min, max) = (self.conn.setup().min_keycode, self.conn.setup().max_keycode);
        let map = self.conn.get_keyboard_mapping(min, max - min + 1).unwrap();
        let map = map.reply().unwrap();
        let mut rows = map.keysyms.chunks_exact(map.keysyms_per_keycode as usize);
        min + rows.position(|row| row[0] == sym).unwrap() as u8
    }
    fn send(&self, kind: u8, sym: u32) {
        xtest::fake_input(&self.conn, kind, self.code(sym), 0, self.root, 0, 0, 0)
            .unwrap()
            .check()
            .unwrap()
    }
    fn down(&self, keys: &[u32]) {
        for key in keys {
            self.send(KEY_PRESS_EVENT, *key)
        }
    }
    fn up(&self, keys: &[u32]) {
        for key in keys.iter().rev() {
            self.send(KEY_RELEASE_EVENT, *key)
        }
    }
    fn press(&self, keys: &[u32]) {
        self.down(keys);
        self.up(keys)
    }
    /// Takes keys as another app would. False when somebody has them.
    fn grab(&self, mask: u16, sym: u32) -> bool {
        let (root, code) = (self.root, self.code(sym));
        let mode = GrabMode::ASYNC;
        let asked = self
            .conn
            .grab_key(false, root, mask.into(), code, mode, mode);
        asked.unwrap().check().is_ok()
    }
    fn release(&self, mask: u16, sym: u32) {
        let asked = self.conn.ungrab_key(self.code(sym), self.root, mask.into());
        asked.unwrap().check().unwrap()
    }
}

struct Othersky {
    shortcuts: Global,
    said: Receiver<Answer>,
}
impl Othersky {
    fn start(toggle: &str, mute: &str) -> Self {
        let (tell, said) = channel();
        let wanted = [toggle, mute].map(String::from);
        let tell = move |answer| drop(tell.send(answer));
        let shortcuts = Global::open(&wanted, Quirks::current(), tell).unwrap();
        Self { shortcuts, said }
    }
    /// The shortcuts used since the last time: which one, and whether a real keyboard did it.
    fn used(&self) -> Vec<(usize, bool)> {
        std::thread::sleep(Duration::from_millis(200));
        let used = self.said.try_iter().map(|answer| match answer {
            Answer::Pressed { which, real } => (which, real),
            _ => panic!("X11 answers at once"),
        });
        used.collect()
    }
    fn choose(&mut self, which: usize, keys: &str) -> Result<(), String> {
        let chosen = self.shortcuts.choose(which, keys);
        chosen.map_err(|e| e.to_string())
    }
    fn states(&self) -> [State; 2] {
        self.shortcuts.shown.rows().map(|row| row.state.clone())
    }
}

const ALT_A: [u32; 3] = [key::Control_L, key::Alt_L, key::a];
const SUPER_J: [u32; 2] = [key::Super_L, key::j];

#[test]
#[ignore = "run with tests/private.sh"]
fn x11_grabs() {
    let person = Keyboard::open(&std::env::var("OUTER").unwrap());
    let program = Keyboard::open(&std::env::var("DISPLAY").unwrap());
    let children = person.conn.query_tree(person.root).unwrap().reply();
    let xephyr = children.unwrap().children.into_iter().find(|w| {
        let window = person.conn.get_window_attributes(*w).unwrap().reply();
        window.is_ok_and(|a| a.map_state == MapState::VIEWABLE)
    });
    let focus = InputFocus::PARENT;
    let focused = person.conn.set_input_focus(focus, xephyr.unwrap(), 0u32);
    focused.unwrap().check().unwrap();

    let mut othersky = Othersky::start("Ctrl+Alt+A", "");
    let set = |keys: &str| State::Set(keys.into());
    assert_eq!(othersky.states(), [set("Ctrl+Alt+A"), State::NotSet]);

    // Only a real press may unmute.
    person.press(&ALT_A);
    assert_eq!(othersky.used(), [(0, true)]);
    program.press(&ALT_A);
    assert_eq!(othersky.used(), [(0, false)]);
    // Num Lock and Caps Lock make no difference, and other keys do nothing.
    for lock in [key::Num_Lock, key::Caps_Lock] {
        person.press(&[lock]);
        person.press(&ALT_A);
        assert_eq!(othersky.used(), [(0, true)]);
        person.press(&[lock]);
    }
    person.press(&[key::Control_L, key::a]);
    assert_eq!(othersky.used(), []);
    // Held keys are one press.
    person.down(&ALT_A);
    std::thread::sleep(Duration::from_millis(1500));
    assert_eq!(othersky.used(), [(0, true)]);
    person.up(&ALT_A);
    assert_eq!(othersky.used(), []);

    // What is refused says why, and changes nothing.
    assert!(program.grab(12, key::k) && program.grab(12 | 2, key::l));
    for (which, keys, why) in [
        (1, "Ctrl+Alt+A", "Used by Othersky to turn on and off"),
        (0, "Ctrl+Alt+K", "Used by flame shot. Try another letter"),
        (0, "Ctrl+Alt+L", "Used by another app. Try another letter"),
        (0, "Shift+J", "Add Ctrl, Alt or Super"),
        (0, "Ctrl+Ж", "Key not available"),
    ] {
        assert_eq!(othersky.choose(which, keys), Err(why.into()));
        assert_eq!(othersky.states(), [set("Ctrl+Alt+A"), State::NotSet]);
    }
    person.press(&ALT_A);
    assert_eq!(othersky.used(), [(0, true)]);
    // None of the refused keys are left behind.
    assert!(program.grab(12, key::l));
    program.release(12, key::l);

    // New keys work at once, and the old ones go back to other apps.
    assert!(!program.grab(12, key::a));
    assert_eq!(othersky.choose(0, "Super+J"), Ok(()));
    assert_eq!(othersky.choose(1, "F9"), Ok(()));
    assert_eq!(othersky.states(), [set("Super+J"), set("F9")]);
    assert!(program.grab(12, key::a));
    program.release(12, key::a);
    person.press(&ALT_A);
    person.press(&SUPER_J);
    person.press(&[key::F9]);
    assert_eq!(othersky.used(), [(0, true), (1, true)]);

    // The same keys again are fine, and none at all is too.
    assert_eq!(othersky.choose(0, "Super+J"), Ok(()));
    assert_eq!(othersky.choose(0, ""), Ok(()));
    assert_eq!(othersky.states(), [State::NotSet, set("F9")]);
    assert!(program.grab(64, key::j));
    person.press(&SUPER_J);
    assert_eq!(othersky.used(), []);

    // Keys that are taken at the start are told, and the other shortcut works.
    let second = Othersky::start("Ctrl+Alt+K", "Ctrl+Alt+M");
    let why = "Used by flame shot. Try another letter";
    let failed = State::Failed(why.into());
    assert_eq!(second.states(), [failed, set("Ctrl+Alt+M")]);
}
