//! The keys the person presses: for a new shortcut, and while they use othersky.
mod physical;
mod x11;
use crate::{Bus, Msg};
use anyhow::Result;
use othersky_desktops::{Quirks, Sees};
use othersky_shortcuts::{Answer, Global, MODS, authorized, name};
pub use othersky_shortcuts::{Line, Login, Pair, Shortcuts, State, used_here, valid_shortcut};
use std::time::{Duration, Instant};
use x11::X11;
use x11rb::{protocol::xproto::ConnectionExt as _, rust_connection::RustConnection};
use xkeysym::Keysym;

fn modifier(mask: u16) -> Vec<String> {
    MODS.iter()
        .filter(|(_, bit)| mask & bit != 0)
        .map(|(s, _)| s.to_string())
        .collect()
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Recorder {
    pub mute: bool,
    pub caps: Vec<String>,
    held: u16,
    pub problem: String,
    latched: u16,
    pub settle: Option<Instant>,
}
pub enum Step {
    Continue,
    Cancel,
    Save(String),
}
impl Recorder {
    pub fn new(mute: bool) -> Self {
        Self {
            mute,
            ..Self::default()
        }
    }
    pub fn key(&mut self, k: String, down: bool, state: u16) -> Step {
        let bit = MODS.iter().find(|(m, _)| *m == k).map_or(0, |(_, b)| *b);
        self.held = if down { state | bit } else { state & !bit } & 77;
        if !down {
            if bit != 0 {
                self.settle = (self.held != 0 && self.problem.is_empty())
                    .then(|| Instant::now() + Duration::from_millis(350))
            }
            return Step::Continue;
        }
        self.settle = None;
        if k == "Escape" || k == "Tab" && self.held == 0 {
            return Step::Cancel;
        }
        if matches!(k.as_str(), "Backspace" | "Delete") && self.held == 0 {
            if self.caps.is_empty() {
                return Step::Save(String::new());
            }
            *self = Self {
                mute: self.mute,
                ..Default::default()
            };
            return Step::Continue;
        }
        self.problem.clear();
        if self.held != 0 {
            self.latched = self.held
        }
        self.caps = modifier(self.latched);
        if bit != 0 || k.is_empty() {
            return Step::Continue;
        }
        let valid = authorized(self.latched, &k);
        self.caps.push(k);
        if !valid {
            self.problem = "Add Ctrl, Alt or Super".into();
            return Step::Continue;
        }
        Step::Save(self.caps.join("+"))
    }
    /// The names of the modifiers that are down right now.
    pub fn held_keys(&self) -> Vec<String> {
        modifier(self.held)
    }
    pub fn settle(&mut self) {
        self.latched = self.held;
        self.caps = modifier(self.held);
        self.settle = None
    }
}

/// A key as the settings card gets it, for desktops without an X11 keyboard to read. Named as
/// [`name`] does, by what the key types without Shift.
pub fn pressed(event: &rune::KeyEvent, base: Option<char>) -> (String, u16, bool) {
    use rune::{Key, Modifier::*};
    let m = event.mods;
    let state = [(m.ctrl, 4), (m.alt, 8), (m.shift, 1), (m.logo, 64)]
        .into_iter()
        .filter(|(held, _)| *held)
        .fold(0, |all, (_, bit)| all | bit);
    let mut down = true;
    let name = match &event.key {
        Key::Modifier { modifier, pressed } => {
            down = *pressed;
            match modifier {
                ControlLeft | ControlRight => "Ctrl",
                AltLeft | AltRight => "Alt",
                ShiftLeft | ShiftRight => "Shift",
                SuperLeft | SuperRight => "Super",
                _ => "",
            }
        }
        Key::Tab => "Tab",
        Key::Escape => "Escape",
        Key::Backspace => "Backspace",
        Key::Delete => "Delete",
        Key::Enter => "Enter",
        Key::PageUp => "PageUp",
        Key::PageDown => "PageDown",
        Key::Left => "Left",
        Key::Right => "Right",
        Key::Up => "Up",
        Key::Down => "Down",
        Key::Home => "Home",
        Key::End => "End",
        Key::Insert => "Insert",
        Key::Function(n) => return (format!("F{n}"), state, down),
        Key::Text(_) | Key::Command(_) => {
            let typed = match &event.key {
                Key::Command(c) => Some(*c),
                Key::Text(s) => s.chars().next(),
                _ => None,
            };
            return (
                base.filter(char::is_ascii)
                    .or(typed)
                    .map_or(String::new(), |c| name(Keysym::from_char(c).raw())),
                state,
                down,
            );
        }
        _ => "",
    };
    (name.into(), state, down)
}

pub struct Keys {
    x11: Option<X11>,
    pub shortcuts: Global,
    pub watch: physical::Watch,
}
impl Keys {
    /// Neither X11 nor a desktop that answers.
    #[cfg(test)]
    pub fn pretend() -> Self {
        Self {
            x11: None,
            shortcuts: Global::pretend(),
            watch: Default::default(),
        }
    }
    // Exclusive layer focus can dismiss what the person is being asked about.
    pub fn tab(&self) -> bool {
        self.x11.is_some()
    }

    pub fn new(bus: Bus, prefs: &crate::Settings, quirks: &'static Quirks) -> Result<Self> {
        let x11 = match quirks.sees {
            Sees::Everything => Some(X11::new(bus.clone())?),
            Sees::OurWindows => None,
        };
        let problem = |text: String, page| {
            let _ = bus.send(Msg::Problem(text, page));
        };
        if let Some(x) = &x11
            && othersky_hands::release_leftovers(&x.conn, x.root).is_err()
        {
            problem("Couldn’t check the keyboard and mouse".into(), 5)
        }
        let tell = bus.clone();
        let shortcuts = Global::open(&prefs.shortcuts(), quirks, move |answer| {
            let _ = tell.send(match answer {
                Answer::States(asked, states) => Msg::Shortcuts(asked, states),
                Answer::Pressed { which, real } => Msg::Used {
                    which,
                    person: real,
                },
                Answer::Login(state) => Msg::Login(state),
            });
        })?;
        // Only a desktop that answers at once can have refused them by now.
        for row in shortcuts.shown.rows() {
            if let State::Failed(why) = &row.state {
                problem(format!("{} · {why}", row.keys), 1)
            }
        }
        Ok(Self {
            watch: x11.as_ref().map(|x| x.watch.clone()).unwrap_or_default(),
            x11,
            shortcuts,
        })
    }
    /// The connection and its root window, where there is X11.
    pub fn x11(&self) -> Option<(&RustConnection, u32)> {
        self.x11.as_ref().map(|x| (&*x.conn, x.root))
    }
    pub fn pointer(&self) -> Result<Option<[f32; 2]>> {
        let Some(x) = &self.x11 else { return Ok(None) };
        let p = x.conn.query_pointer(x.root)?.reply()?;
        let unit = crate::outputs::unit();
        Ok(Some([p.root_x, p.root_y].map(|v| f32::from(v) / unit)))
    }
    pub fn focus(&self) -> Option<u32> {
        self.x11.as_ref()?.focus()
    }
    pub fn is_panel(&self, id: u32) -> bool {
        self.x11.as_ref().is_some_and(|x| x.is_panel(id))
    }
    pub fn restore(&self, id: u32) {
        if let Some(x) = &self.x11 {
            x.restore(id)
        }
    }
    pub fn question(&self, on: bool) {
        if let Some(x) = &self.x11 {
            x.question(on)
        }
    }
    /// Has the keyboard to itself while the person presses new keys. Without X11 the settings card
    /// has it. Either way they come as [`Msg::Pressed`].
    pub fn record(&self, on: bool) -> Result<()> {
        self.x11.as_ref().map_or(Ok(()), |x| x.record(on))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn letting_go_keeps_both_keys() {
        let mut r = Recorder::default();
        r.key("Alt".into(), true, 4);
        r.key("Alt".into(), false, 12);
        assert!(r.settle.is_some());
        r.key("Ctrl".into(), false, 4);
        assert!(r.settle.is_none());
        assert!(matches!(r.key("K".into(),true,0),Step::Save(s) if s=="Ctrl+Alt+K"));
    }
    #[test]
    fn the_settings_card_names_keys_as_x11_does() {
        use rune::{Key, KeyEvent, Modifier, Mods};
        let ctrl = Mods::CTRL | Mods::CMD;
        let ctrl_shift = ctrl | Mods::SHIFT;
        let modifier = |modifier, pressed| Key::Modifier { modifier, pressed };
        for (key, mods, base, expected) in [
            (
                modifier(Modifier::ControlLeft, true),
                ctrl,
                None,
                ("Ctrl", 4, true),
            ),
            (
                modifier(Modifier::SuperRight, false),
                Mods::NONE,
                None,
                ("Super", 0, false),
            ),
            (
                Key::Command('a'),
                ctrl | Mods::ALT,
                Some('a'),
                ("A", 12, true),
            ),
            (Key::Command('!'), ctrl_shift, Some('1'), ("1", 5, true)),
            (Key::Text(" ".into()), ctrl, Some(' '), ("Space", 4, true)),
            (
                Key::Text("+".into()),
                Mods::ALT,
                Some('+'),
                ("Plus", 8, true),
            ),
            (Key::Command('v'), ctrl, Some('м'), ("V", 4, true)),
            (Key::Function(9), Mods::NONE, None, ("F9", 0, true)),
            (Key::CapsLock, Mods::NONE, None, ("", 0, true)),
        ] {
            let (name, state, down) = pressed(&KeyEvent { key, mods }, base);
            assert_eq!((name.as_str(), state, down), expected);
        }
    }
    #[test]
    fn partial_release_and_clear() {
        let mut r = Recorder::default();
        r.key("Shift".into(), true, 12);
        r.key("Shift".into(), false, 13);
        r.settle();
        assert_eq!(r.caps, ["Ctrl", "Alt"]);
        assert!(matches!(r.key("Escape".into(), true, 12), Step::Cancel));
        r.key("Backspace".into(), true, 0);
        assert!(matches!(r.key("Backspace".into(),true,0),Step::Save(s) if s.is_empty()));
    }
}
