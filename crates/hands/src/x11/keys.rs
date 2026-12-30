use super::*;
use crate::names::{physical, symbol};
use xkeysym::Keysym;

const KEYBOARD: u16 = 256;

impl Typing for X11 {
    fn press(hands: &mut Rules<Self>, name: &str, mods: &[String], go: &AtomicBool) -> Result<()> {
        if mods.is_empty() && hands.held().is_empty() && name.chars().count() == 1 {
            return Self::type_text(hands, name, go);
        }
        let before = hands.down.len();
        hands.modifiers(mods, false, go)?;
        if name.len() == 1 && name.as_bytes()[0].is_ascii_graphic() {
            hands.printable(name.as_bytes()[0], go)?;
        } else {
            let (code, shift) = match physical(name) {
                Some(pair) => pair,
                None => (hands.desk.key_for(symbol(name)?, go)?, false),
            };
            hands.stroke(code, shift, go)?;
        }
        hands.release_to(before, go)
    }

    fn type_text(hands: &mut Rules<Self>, text: &str, go: &AtomicBool) -> Result<()> {
        hands.private(Gate::TEXT)?;
        hands.terminal(Gate::TEXT)?;
        hands.without_modifiers(go, |hands| {
            let caps = xkb::get_state(&*hands.desk.conn, KEYBOARD)?
                .reply()?
                .locked_mods
                .contains(ModMask::LOCK);
            if caps {
                hands.desk.caps(false)?
            }
            let result = hands.characters(text, go);
            if caps {
                hands.desk.caps(true)?
            }
            result
        })
    }

    fn shortcut(hands: &mut Rules<Self>, name: &str, _: &AtomicBool) -> Result<()> {
        hands.desk.shortcut(name)
    }
}

impl Rules<X11> {
    fn stroke(&mut self, code: u8, shift: bool, go: &AtomicBool) -> Result<()> {
        self.modifiers(&[], shift, go)?;
        self.tap(Input::Key(code), go)
    }

    fn printable(&mut self, ch: u8, go: &AtomicBool) -> Result<()> {
        let state = xkb::get_state(&*self.desk.conn, KEYBOARD)?.reply()?;
        let map = xkb::get_map(
            &*self.desk.conn,
            KEYBOARD,
            xkb::MapPart::KEY_SYMS,
            Default::default(),
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            Default::default(),
            0,
            0,
            0,
            0,
            0,
            0,
        )?
        .reply()?;
        let rows = map
            .map
            .syms_rtrn
            .ok_or_else(|| anyhow::anyhow!("Missing keyboard map"))?;
        // Core keyboard mappings flatten groups and AltGr levels into the same columns.
        // Prefer the active XKB group, borrowing a Latin group only for this stroke.
        let active = u8::from(state.group);
        for group in std::iter::once(active).chain((0..4).filter(|g| *g != active)) {
            for (i, row) in rows.iter().enumerate() {
                let width = usize::from(row.width);
                let offset = usize::from(group) * width;
                for level in 0..width.min(2) {
                    if row.syms.get(offset + level) != Some(&u32::from(ch)) {
                        continue;
                    }
                    let code = map.first_key_sym + i as u8;
                    if group == active {
                        return self.stroke(code, level == 1, go);
                    }
                    ensure!(
                        state.base_group == 0 && state.latched_group == 0,
                        "Keyboard group busy"
                    );
                    self.desk.group(group.into())?;
                    let result = self.stroke(code, level == 1, go);
                    self.desk.group(state.locked_group)?;
                    return result;
                }
            }
        }
        let code = self.desk.key_for(u32::from(ch), go)?;
        self.stroke(code, false, go)
    }

    fn characters(&mut self, text: &str, go: &AtomicBool) -> Result<()> {
        let mut chars = text.chars().peekable();
        while let Some(ch) = chars.next() {
            check(go)?;
            let code = match ch {
                '\0' => bail!("Cannot type NUL"),
                '\r' => {
                    chars.next_if_eq(&'\n');
                    36
                }
                '\n' => 36,
                '\t' => 23,
                _ => self.desk.key_for(Keysym::from_char(ch).raw(), go)?,
            };
            self.tap(Input::Key(code), go)?;
        }
        Ok(())
    }
}

impl X11 {
    /// A key that types this symbol, borrowed for a while if there is none.
    fn key_for(&self, symbol: u32, go: &AtomicBool) -> Result<u8> {
        self.mapping.lookup(&self.conn, symbol, go)
    }

    fn group(&self, group: xkb::Group) -> Result<()> {
        xkb::latch_lock_state(
            &*self.conn,
            KEYBOARD,
            ModMask::default(),
            ModMask::default(),
            true,
            group,
            ModMask::default(),
            false,
            0,
        )?
        .check()?;
        Ok(())
    }

    fn caps(&self, on: bool) -> Result<()> {
        xkb::latch_lock_state(
            &*self.conn,
            KEYBOARD,
            ModMask::LOCK,
            if on {
                ModMask::LOCK
            } else {
                ModMask::default()
            },
            false,
            xkb::Group::M1,
            ModMask::default(),
            false,
            0,
        )?
        .check()?;
        Ok(())
    }
}
