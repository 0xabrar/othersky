use super::*;
use crate::names::{physical, symbol};
use othersky_desktops::Shortcuts;
use xkeysym::Keysym;

#[derive(Clone, Copy)]
struct Stroke {
    key: Input,
    shift: bool,
    level3: bool,
}
impl Stroke {
    fn chord_letter(ch: char, mapped: Option<&eis::Stroke>) -> Option<Self> {
        let code = match mapped {
            Some(s) => s.code,
            None => physical(&ch.to_string())?.0,
        };
        // Caps Lock changes text, but must not add Shift to a shortcut.
        Some(Self {
            key: Input::Key(code),
            shift: ch.is_ascii_uppercase(),
            level3: mapped.is_some_and(|s| s.level3),
        })
    }
    fn plain(key: Input) -> Self {
        Self {
            key,
            shift: false,
            level3: false,
        }
    }
}

impl Portal {
    fn character(&self, ch: char) -> Result<Stroke> {
        match ch {
            '\r' | '\n' => return Ok(Stroke::plain(Input::Key(36))),
            '\t' => return Ok(Stroke::plain(Input::Key(23))),
            c if c.is_control() => bail!("Unsupported control character"),
            _ => {}
        }
        match &self.transport {
            Transport::View => bail!("View only"),
            Transport::Bus => Ok(Stroke::plain(Input::Symbol(Keysym::from_char(ch).raw()))),
            Transport::Eis(eis) => {
                let s = eis
                    .keys
                    .get(&ch)
                    .context("Character unavailable on this keyboard")?;
                Ok(Stroke {
                    key: Input::Key(s.code),
                    shift: s.shift,
                    level3: s.level3,
                })
            }
        }
    }
    fn revision(&self) -> u64 {
        match &self.transport {
            Transport::Eis(e) => e.revision,
            _ => 0,
        }
    }
}

fn stroke(hands: &mut Rules<Portal>, s: Stroke, mods: &[String], go: &AtomicBool) -> Result<()> {
    ensure!(!hands.down.contains(&s.key), "Key held");
    let before = hands.down.len();
    hands.modifiers(mods, s.shift, go)?;
    if s.level3 {
        hands.edge(Input::Key(108), true, go)?
    }
    hands.edge(s.key, true, go)?;
    hands.release_to(before, go)
}

impl Typing for Portal {
    fn type_text(hands: &mut Rules<Self>, text: &str, go: &AtomicBool) -> Result<()> {
        // Resolve the whole string before sending anything. Never guess a physical layout.
        let revision = hands.desk.revision();
        let mut strokes = Vec::new();
        let mut chars = text.chars().peekable();
        while let Some(ch) = chars.next() {
            check(go)?;
            if ch == '\r' {
                chars.next_if_eq(&'\n');
            }
            strokes.push(hands.desk.character(ch)?);
        }
        hands.without_modifiers(go, |hands| {
            for s in strokes {
                hands.look()?;
                ensure!(revision == hands.desk.revision(), "Keyboard layout changed");
                stroke(hands, s, &[], go)?;
            }
            Ok(())
        })
    }

    fn press(hands: &mut Rules<Self>, name: &str, mods: &[String], go: &AtomicBool) -> Result<()> {
        let mut chars = name.chars();
        let s = if let (Some(ch), None) = (chars.next(), chars.next()) {
            if ch.is_ascii_alphabetic()
                && (!mods.is_empty() || hands.down.iter().any(|i| i.modifier().is_some()))
                && let Transport::Eis(eis) = &hands.desk.transport
            {
                Stroke::chord_letter(ch, eis.keys.get(&ch)).context("Unknown shortcut key")?
            } else {
                hands.desk.character(ch)?
            }
        } else if let Some((code, shift)) = physical(name) {
            Stroke {
                key: Input::Key(code),
                shift,
                level3: false,
            }
        } else if matches!(hands.desk.transport, Transport::Bus) {
            Stroke::plain(Input::Symbol(symbol(name)?))
        } else {
            bail!("Unsupported key")
        };
        stroke(hands, s, mods, go)
    }

    fn shortcut(hands: &mut Rules<Self>, name: &str, go: &AtomicBool) -> Result<()> {
        let Shortcuts::Keys {
            launcher,
            bare_desktop,
            left,
            right,
        } = hands.desk.quirks.shortcuts
        else {
            bail!("No desktop shortcuts")
        };
        let names = match name {
            "spotlight" | "spotlight_window" => launcher,
            "show_desktop" => bare_desktop,
            "space_left" => left,
            "space_right" => right,
            _ => bail!("Unknown shortcut"),
        };
        if !hands.down.is_empty() {
            let (key, mods) = names.split_last().context("Empty shortcut")?;
            let mods: Vec<_> = mods.iter().map(|m| m.to_string()).collect();
            return Self::press(hands, key, &mods, go);
        }
        // Only the named desktop combinations above may skip the focused window.
        let mut send = |input, down| {
            let gate = Gate::Key {
                roaming: true,
                down,
            };
            Self::guarded(hands, gate, go, |hands| hands.deliver(input, down))
        };
        let keys = names.iter().map(|name| Some(Input::Key(physical(name)?.0)));
        let keys: Option<Vec<_>> = keys.collect();
        let keys = keys.context("Unknown shortcut key")?;
        for &key in &keys {
            send(key, true)?;
        }
        for &key in keys.iter().rev() {
            send(key, false)?;
        }
        Ok(())
    }
}

#[test]
fn chord_letters_keep_layout_positions_without_caps_shift() {
    let c = Stroke::chord_letter('c', None).unwrap();
    assert!(c.key == Input::Key(54) && !c.shift);
    let mapped = eis::Stroke {
        code: 52,
        shift: true,
        level3: false,
    };
    let y = Stroke::chord_letter('y', Some(&mapped)).unwrap();
    assert!(y.key == Input::Key(52) && !y.shift);
    assert!(Stroke::chord_letter('C', None).unwrap().shift);
}
