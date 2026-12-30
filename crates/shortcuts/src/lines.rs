//! The lines that make each desktop run othersky.
use super::{COMMANDS, Line, Pair, State, config};
use othersky_core::Desktop;
use std::{env, path::PathBuf};
use xkeysym::Keysym;

/// The answer of a route that can't add them itself.
pub(crate) fn by_hand(keys: &Pair) -> [State; 2] {
    [0, 1].map(|which| match keys[which].as_str() {
        "" => State::NotSet,
        k if Desktop::current() == Desktop::Hyprland => State::ByHand(
            config::hyprland_line(which, k).unwrap_or_else(|| line(Desktop::Hyprland, which, k)),
        ),
        k => State::ByHand(line(Desktop::current(), which, k)),
    })
}
/// The line that makes `keys` run one of the two commands.
pub(crate) fn line(desktop: Desktop, which: usize, keys: &str) -> Line {
    let home = env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_default();
    let lua = desktop == Desktop::Hyprland && home.join("hypr/hyprland.lua").exists();
    let (desktop, file) = match desktop {
        Desktop::Sway => ("Sway", "sway/config"),
        Desktop::Niri => ("Niri", "niri/config.kdl"),
        Desktop::Hyprland if lua => ("Hyprland", "hypr/hyprland.lua"),
        Desktop::Hyprland => ("Hyprland", "hypr/hyprland.conf"),
        _ => ("", ""),
    };
    Line {
        text: written(desktop, lua, which, keys, &command()),
        desktop,
        file: Some(home.join(file)).filter(|f| f.is_file()),
        in_settings: desktop.is_empty(),
    }
}
/// The same line for a command somewhere else. `desktop` is the name in [`Line`].
pub(crate) fn written(desktop: &str, lua: bool, which: usize, keys: &str, command: &str) -> String {
    let (mods, key) = keys.rsplit_once('+').unwrap_or(("", keys));
    let mods = mods.split('+').filter(|m| !m.is_empty());
    let name = keysym(key);
    let action = COMMANDS[which];
    let shell = if command
        .chars()
        .all(|c| c.is_alphanumeric() || "/._-".contains(c))
    {
        command.to_owned()
    } else {
        format!("'{}'", command.replace('\'', r"'\''"))
    };
    let quoted = |s: &str| format!("\"{}\"", s.replace('\\', r"\\").replace('"', "\\\""));
    match desktop {
        "Sway" => {
            let mut all: Vec<_> = mods
                .map(|m| if m == "Super" { "Mod4" } else { m })
                .collect();
            all.push(&name);
            // Held keys repeat, and would turn it on and off. Sway has this since 1.5.
            let keys = all.join("+");
            format!("bindsym --no-repeat {keys} exec {shell} --{action}")
        }
        "Niri" => {
            let mut all: Vec<_> = mods.collect();
            let name = if name.len() == 1 { key } else { &name };
            all.push(name);
            let command = quoted(command);
            let keys = all.join("+");
            format!("{keys} repeat=false {{ spawn {command} \"--{action}\"; }}")
        }
        "Hyprland" if lua => {
            let mut all: Vec<_> = mods.map(str::to_uppercase).collect();
            all.push(if name.len() == 1 { key.into() } else { name });
            let run = quoted(&format!("{shell} --{action}"));
            format!("hl.bind(\"{}\", hl.dsp.exec_cmd({run}))", all.join(" + "))
        }
        "Hyprland" => {
            let mods: Vec<_> = mods.map(str::to_uppercase).collect();
            let name = if name.len() == 1 { key } else { &name };
            format!(
                "bind = {}, {name}, exec, {shell} --{action}",
                mods.join(" ")
            )
        }
        _ => format!("{shell} --{action}"),
    }
}
/// The name xkb has for a key, which is what the configs use.
pub(crate) fn keysym(key: &str) -> String {
    match key {
        "Enter" => "Return",
        "Backspace" => "BackSpace",
        "PageUp" => "Page_Up",
        "PageDown" => "Page_Down",
        "Space" => "space",
        "Plus" => "plus",
        _ => {
            let mut chars = key.chars();
            return match (chars.next(), chars.next()) {
                (Some(c), None) => {
                    let c = c.to_lowercase().next().unwrap_or(c);
                    let name = Keysym::from_char(c).name().unwrap_or_default();
                    name.strip_prefix("XK_").map_or(c.into(), str::to_owned)
                }
                _ => key.to_owned(),
            };
        }
    }
    .into()
}
/// Always the full path. The desktop runs the line with a PATH of its own, which can lack
/// ~/.local/bin even where ours has it.
pub(crate) fn command() -> String {
    othersky_core::exe().display().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_follow_each_desktop() {
        let othersky = "othersky";
        for (desktop, lua, keys, line) in [
            (
                "Sway",
                false,
                "Ctrl+Alt+A",
                "bindsym --no-repeat Ctrl+Alt+a exec othersky --toggle",
            ),
            (
                "Sway",
                false,
                "Super+Shift+PageDown",
                "bindsym --no-repeat Mod4+Shift+Page_Down exec othersky --toggle",
            ),
            (
                "Niri",
                false,
                "Ctrl+Alt+A",
                r#"Ctrl+Alt+A repeat=false { spawn "othersky" "--toggle"; }"#,
            ),
            (
                "Niri",
                false,
                "Super+,",
                r#"Super+comma repeat=false { spawn "othersky" "--toggle"; }"#,
            ),
            (
                "Hyprland",
                false,
                "Ctrl+Alt+A",
                "bind = CTRL ALT, A, exec, othersky --toggle",
            ),
            (
                "Hyprland",
                false,
                "F9",
                "bind = , F9, exec, othersky --toggle",
            ),
            (
                "Hyprland",
                true,
                "Super+Enter",
                r#"hl.bind("SUPER + Return", hl.dsp.exec_cmd("othersky --toggle"))"#,
            ),
            ("", false, "Ctrl+Alt+A", "othersky --toggle"),
        ] {
            assert_eq!(written(desktop, lua, 0, keys, othersky), line);
        }
    }
    #[test]
    fn a_line_never_depends_on_the_path() {
        let exe = othersky_core::exe();
        assert!(exe.is_absolute());
        for desktop in [
            Desktop::Sway,
            Desktop::Niri,
            Desktop::Hyprland,
            Desktop::Other,
        ] {
            let text = line(desktop, 0, "F9").text;
            assert!(text.contains(exe.to_str().unwrap()), "{text}");
        }
    }
    #[test]
    fn an_odd_folder_stays_one_word() {
        let path = "/home/a b/it's/othersky";
        assert_eq!(
            written("Sway", false, 1, "F9", path),
            r"bindsym --no-repeat F9 exec '/home/a b/it'\''s/othersky' --mute"
        );
        assert_eq!(
            written("Niri", false, 1, "F9", path),
            r#"F9 repeat=false { spawn "/home/a b/it's/othersky" "--mute"; }"#
        );
    }
}
