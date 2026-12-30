//! Keys as the person reads them, such as "Ctrl+Alt+A".
use anyhow::{Context, Result, ensure};
use xkeysym::{Keysym, key};

/// The modifiers, in the order they are shown, with their bits in X11.
pub const MODS: [(&str, u16); 4] = [("Ctrl", 4), ("Alt", 8), ("Shift", 1), ("Super", 64)];
/// The name of a key, by its symbol without Shift.
pub fn name(sym: u32) -> String {
    match sym {
        key::Control_L | key::Control_R => "Ctrl",
        key::Alt_L | key::Alt_R => "Alt",
        key::Shift_L | key::Shift_R => "Shift",
        key::Super_L | key::Super_R => "Super",
        key::Tab => "Tab",
        key::Escape => "Escape",
        key::BackSpace => "Backspace",
        key::Delete => "Delete",
        key::Return => "Enter",
        key::space => "Space",
        key::Prior => "PageUp",
        key::Next => "PageDown",
        key::plus => "Plus",
        key::Left => "Left",
        key::Right => "Right",
        key::Up => "Up",
        key::Down => "Down",
        key::Home => "Home",
        key::End => "End",
        key::Insert => "Insert",
        key::F1..=key::F24 => return format!("F{}", sym - key::F1 + 1),
        _ => {
            return Keysym::new(sym)
                .key_char()
                .filter(|c| !c.is_control() && *c != '+')
                .map(|c| c.to_uppercase().to_string())
                .unwrap_or_default();
        }
    }
    .into()
}
/// The bits of the modifiers, and the key.
pub(crate) fn parse_shortcut(shortcut: &str) -> Result<(u16, &str)> {
    let mut parts = shortcut.split('+');
    let k = parts.next_back().unwrap();
    let mut mask = 0;
    for p in parts {
        let bit = MODS
            .iter()
            .find(|(m, _)| *m == p)
            .context("Unknown modifier")?
            .1;
        ensure!(mask & bit == 0, "Duplicate modifier");
        mask |= bit;
    }
    Ok((mask, k))
}
pub fn valid_shortcut(s: &str) -> bool {
    s.is_empty()
        || (s.len() <= 60
            && parse_shortcut(s)
                .is_ok_and(|(mask, k)| authorized(mask, k) && k.chars().count() <= 10))
}
/// Whether these keys may be a shortcut. Without a modifier only the function keys may.
pub fn authorized(mask: u16, k: &str) -> bool {
    !k.is_empty()
        && !MODS.iter().any(|(m, _)| *m == k)
        && (mask & 76 != 0
            || k.strip_prefix('F')
                .and_then(|n| n.parse::<u8>().ok())
                .is_some_and(|n| (1..=24).contains(&n)))
}

#[cfg(test)]
#[test]
fn modifier_required_except_for_function_keys() {
    assert!(valid_shortcut("F12"));
    assert!(!valid_shortcut("F25"));
    assert!(!valid_shortcut("Shift+K"));
    assert!(valid_shortcut("Ctrl+Alt+Shift+Super+PageDown"));
    assert!(!valid_shortcut("Ctrl+Ctrl+J"));
}
