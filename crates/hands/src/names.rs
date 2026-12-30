//! Skydive's names for keys. A key is an XKB code, which is the kernel's plus eight.
use anyhow::{Result, bail, ensure};
use xkeysym::{Keysym, key};

pub(crate) fn modifier(name: &str) -> Option<u8> {
    Some(match name.to_ascii_lowercase().as_str() {
        "shift" => 50,
        "right_shift" => 62,
        "ctrl" | "control" => 37,
        "right_ctrl" | "right_control" => 105,
        "alt" | "option" => 64,
        "right_alt" | "right_option" => 108,
        "cmd" | "command" | "super" | "meta" | "logo" | "win" | "windows" => 133,
        _ => return None,
    })
}

// Physical holds use the advertised US positions (evdev plus eight).
pub(crate) fn physical(name: &str) -> Option<(u8, bool)> {
    if let Some(code) = modifier(name) {
        return Some((code, false));
    }
    for (base, plain, shift) in [
        (10, "1234567890-=", "!@#$%^&*()_+"),
        (24, "qwertyuiop[]", "QWERTYUIOP{}"),
        (38, "asdfghjkl;'\u{60}", "ASDFGHJKL:\"~"),
        (51, "\\zxcvbnm,./", "|ZXCVBNM<>?"),
    ] {
        if name.len() == 1 {
            if let Some(i) = plain.find(name) {
                return Some((base + i as u8, false));
            }
            if let Some(i) = shift.find(name) {
                return Some((base + i as u8, true));
            }
        }
    }
    let lower = name.to_ascii_lowercase();
    let code = match lower.as_str() {
        "escape" | "esc" => 9,
        "minus" => 20,
        "equal" => 21,
        "plus" => return Some((21, true)),
        "backspace" => 22,
        "tab" | "\t" => 23,
        "left_bracket" | "bracketleft" => 34,
        "right_bracket" | "bracketright" => 35,
        "enter" | "return" | "\r" | "\n" => 36,
        "semicolon" => 47,
        "apostrophe" | "quote" => 48,
        "grave" | "backquote" => 49,
        "tilde" => return Some((49, true)),
        "backslash" => 51,
        "comma" => 59,
        "period" => 60,
        "slash" => 61,
        "space" | " " => 65,
        "home" => 110,
        "end" => 115,
        "up" | "arrowup" => 111,
        "down" | "arrowdown" => 116,
        "left" | "arrowleft" => 113,
        "right" | "arrowright" => 114,
        "pageup" | "page_up" | "pgup" => 112,
        "pagedown" | "page_down" | "pgdn" => 117,
        "delete" | "del" => 119,
        "insert" => 118,
        "printscreen" | "print_screen" | "prtsc" | "print" => 107,
        "pause" => 127,
        "num_lock" | "numlock" => 77,
        "caps_lock" | "capslock" => 66,
        _ => match lower.strip_prefix('f')?.parse::<u8>().ok()? {
            n @ 1..=10 => 66 + n,
            n @ 11..=12 => 84 + n,
            _ => return None,
        },
    };
    Some((code, false))
}

pub(crate) fn symbol(name: &str) -> Result<u32> {
    let lower = name.to_ascii_lowercase();
    Ok(match lower.as_str() {
        "volume_up" | "volumeup" => key::XF86_AudioRaiseVolume,
        "volume_down" | "volumedown" => key::XF86_AudioLowerVolume,
        "volume_mute" | "volumemute" | "mute" => key::XF86_AudioMute,
        "media_play_pause" | "play_pause" => key::XF86_AudioPlay,
        "media_next" | "media_next_track" => key::XF86_AudioNext,
        "media_prev" | "media_prev_track" => key::XF86_AudioPrev,
        _ => {
            if let Some(n @ 13..=24) = lower.strip_prefix('f').and_then(|v| v.parse::<u32>().ok()) {
                return Ok(key::F1 + n - 1);
            }
            let mut chars = name.chars();
            let Some(ch) = chars.next() else {
                bail!("Empty key")
            };
            ensure!(ch != '\0' && chars.next().is_none(), "Unknown key");
            Keysym::from_char(ch).raw()
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn physical_holds_keep_us_positions() {
        for ch in ' '..='~' {
            assert!(physical(&ch.to_string()).is_some());
        }
        assert_eq!(physical("A"), Some((38, true)));
        assert_eq!(physical("+"), Some((21, true)));
        assert_eq!(physical("right_option"), physical("right_alt"));
        assert_eq!(physical("windows"), physical("cmd"));
        assert!(symbol("fn").is_err());
        assert!(symbol("f25").is_err());
    }
}
