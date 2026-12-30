use super::*;
use crate::names::{physical, symbol};
use rustix::fs::{MemfdFlags, memfd_create};
use std::{fs::File, io::Write, os::fd::AsFd};
use xkbcommon::xkb;

pub(super) fn mask(held: &[Input]) -> u32 {
    held.iter().fold(0, |mask, input| {
        mask | match input.modifier() {
            Some("shift") => 1,
            Some("ctrl") => 4,
            Some("alt") => 8,
            Some("logo") => 64,
            _ => 0,
        }
    })
}

// These evdev slots do not overlap any key that can be held.
const FIRST: u8 = 150;
const SLOTS: usize = 30;
fn compile(symbols: &[u32]) -> Result<xkb::Keymap> {
    use std::fmt::Write;
    let mut map = String::from(
        r#"xkb_keymap {
        xkb_keycodes { include "evdev" };
        xkb_types { include "complete" };
        xkb_compatibility { include "complete" };
        xkb_symbols { include "pc+us"
    "#,
    );
    for (i, sym) in symbols.iter().enumerate() {
        writeln!(
            map,
            "replace key <I{}> {{ [ 0x{sym:x} ] }};",
            FIRST as usize + i
        )?;
    }
    map.push_str("}; };");
    let context = xkb::Context::new(xkb::CONTEXT_NO_ENVIRONMENT_NAMES);
    xkb::Keymap::new_from_string(
        &context,
        map,
        xkb::KEYMAP_FORMAT_TEXT_V1,
        xkb::KEYMAP_COMPILE_NO_FLAGS,
    )
    .context("Cannot create virtual keymap")
}

impl Wlr {
    pub(super) fn keymap(&self, symbols: &[u32], held: &[Input]) -> Result<()> {
        let mut map = compile(symbols)?.get_as_string(xkb::KEYMAP_FORMAT_TEXT_V1);
        map.push('\0');
        let mut file = File::from(memfd_create("othersky-keys", MemfdFlags::CLOEXEC)?);
        file.write_all(map.as_bytes())?;
        let k = self.keyboard.as_ref().context("No virtual keyboard")?;
        k.keymap(1, file.as_fd(), map.len().try_into()?);
        k.modifiers(mask(held), 0, 0, 0);
        Ok(())
    }
}

/// Puts these symbols on the free keys, from `FIRST` on.
fn lend(hands: &mut Rules<Wlr>, symbols: &[u32], go: &AtomicBool) -> Result<()> {
    Wlr::guarded(hands, Gate::TEXT, go, |hands| {
        hands.desk.keymap(symbols, &hands.down)
    })
}

impl Typing for Wlr {
    fn press(hands: &mut Rules<Self>, name: &str, mods: &[String], go: &AtomicBool) -> Result<()> {
        if mods.is_empty() && hands.held().is_empty() && name.chars().count() == 1 {
            return Self::type_text(hands, name, go);
        }
        let (code, shift) = if let Some(pair) = physical(name) {
            pair
        } else {
            lend(hands, &[symbol(name)?], go)?;
            (FIRST, false)
        };
        let before = hands.down.len();
        hands.modifiers(mods, shift, go)?;
        hands.tap(Input::Key(code), go)?;
        hands.release_to(before, go)
    }

    fn type_text(hands: &mut Rules<Self>, text: &str, go: &AtomicBool) -> Result<()> {
        hands.without_modifiers(go, |hands| {
            let mut chars = text.chars().peekable();
            while chars.peek().is_some() {
                check(go)?;
                let mut symbols = vec![];
                let mut keys = vec![];
                while symbols.len() < SLOTS
                    && keys.len() < 256
                    && let Some(ch) = chars.next()
                {
                    let code = match ch {
                        '\0' => bail!("Cannot type NUL"),
                        '\r' => {
                            chars.next_if_eq(&'\n');
                            36
                        }
                        '\n' => 36,
                        '\t' => 23,
                        _ => {
                            let sym = xkeysym::Keysym::from_char(ch).raw();
                            let index =
                                symbols.iter().position(|s| *s == sym).unwrap_or_else(|| {
                                    symbols.push(sym);
                                    symbols.len() - 1
                                });
                            FIRST + index as u8
                        }
                    };
                    keys.push(code);
                }
                if !symbols.is_empty() {
                    lend(hands, &symbols, go)?;
                }
                for code in keys {
                    hands.tap(Input::Key(code), go)?;
                }
            }
            Ok(())
        })
    }

    fn shortcut(hands: &mut Rules<Self>, name: &str, go: &AtomicBool) -> Result<()> {
        // It goes to the desktop, whatever has the focus.
        let gate = Gate::Key {
            roaming: true,
            down: true,
        };
        Self::guarded(hands, gate, go, |hands| {
            shortcut(hands.desk.quirks.shortcuts, name)
        })
    }
}

#[test]
fn virtual_map_resolves_unicode_and_preserves_chords() {
    let symbols: Vec<_> = "a💭é中!"
        .chars()
        .cycle()
        .take(SLOTS)
        .map(|ch| xkeysym::Keysym::from_char(ch).raw())
        .collect();
    let map = compile(&symbols).unwrap();
    let state = xkb::State::new(&map);
    for (i, sym) in symbols.iter().enumerate() {
        assert_eq!(
            state
                .key_get_one_sym((u32::from(FIRST) + i as u32).into())
                .raw(),
            *sym
        );
    }
    assert_eq!(state.key_get_utf8(38u32.into()), "a");
    assert_eq!(mask(&[Input::Key(37), Input::Key(50), Input::Key(62)]), 5);
}
