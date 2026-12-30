//! Terminals are blocked, because typing there can do anything. This knows them by name.
use std::{collections::HashSet, env, fs, path::Path};

/// Common ones, and every installed app that calls itself a terminal emulator.
pub struct Terminals(HashSet<String>);
impl Default for Terminals {
    fn default() -> Self {
        const COMMON: &str = "xterm uxterm rxvt urxvt urxvtc alacritty
            kitty konsole yakuake gnome-terminal gnome-terminal-server org.gnome.terminal
            org.gnome.console kgx org.gnome.ptyxis ptyxis xfce4-terminal xfce4-terminal-dropdown
            terminator tilix com.gexperts.tilix mate-terminal lxterminal qterminal
            sakura foot footclient st st-256color wezterm
            org.wezfurlong.wezterm ghostty com.mitchellh.ghostty org.kde.konsole x-terminal-emulator terminology
            guake tilda x-terminal roxterm deepin-terminal io.elementary.terminal
            cosmic-term com.system76.cosmicterm";
        Self(COMMON.split_whitespace().map(String::from).collect())
    }
}

impl Terminals {
    pub fn installed() -> Self {
        let Self(mut classes) = Self::default();
        let home = env::var_os("XDG_DATA_HOME")
            .map(std::path::PathBuf::from)
            .or_else(|| env::var_os("HOME").map(|h| Path::new(&h).join(".local/share")));
        let dirs =
            env::var_os("XDG_DATA_DIRS").unwrap_or_else(|| "/usr/local/share:/usr/share".into());
        for dir in home
            .into_iter()
            .chain(env::split_paths(&dirs))
            .filter(|p| p.is_absolute())
        {
            Self::scan(&dir.join("applications"), &mut classes);
        }
        Self(classes)
    }
    fn scan(dir: &Path, classes: &mut HashSet<String>) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                Self::scan(&path, classes);
                continue;
            }
            if path.extension().is_some_and(|ext| ext == "desktop")
                && path.is_file()
                && let Ok(text) = fs::read_to_string(&path)
                && let Some(id) = path.file_stem().and_then(|s| s.to_str())
                && let Some(class) = desktop_class(&text, id)
            {
                classes.insert(class.to_ascii_lowercase());
                classes.insert(id.to_ascii_lowercase());
            }
        }
    }
    /// `app` is a window class on X11 and an app id on Wayland.
    pub fn has(&self, app: &str) -> bool {
        self.0.contains(&app.to_ascii_lowercase())
    }
}

fn desktop_class<'a>(text: &'a str, id: &'a str) -> Option<&'a str> {
    let mut terminal = false;
    let mut class = None;
    let mut exec = None;
    let mut entry = false;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            entry = line == "[Desktop Entry]";
            continue;
        }
        if !entry {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = value.trim();
        match key.trim() {
            "Categories" => terminal = value.split(';').any(|s| s.trim() == "TerminalEmulator"),
            "StartupWMClass" if !value.is_empty() => class = Some(value),
            "Exec" => {
                exec = value
                    .split_whitespace()
                    .find(|s| {
                        !s.contains('=')
                            && !s.starts_with('-')
                            && !matches!(*s, "env" | "/usr/bin/env")
                    })
                    .and_then(|s| s.trim_matches('"').rsplit('/').next())
            }
            _ => (),
        }
    }
    if terminal {
        Some(class.or(exec).filter(|s| !s.is_empty()).unwrap_or(id))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_terminal_desktop_entries_add_classes() {
        let entry = "[Desktop Entry]\nCategories=System;TerminalEmulator;\nExec=/opt/bin/term %U\n";
        assert_eq!(desktop_class(entry, "id"), Some("term"));
        assert_eq!(
            desktop_class(
                &format!("{entry}StartupWMClass=TerminalApp\n[Desktop Action new]\nExec=other"),
                "id"
            ),
            Some("TerminalApp")
        );
        assert_eq!(
            desktop_class("[Desktop Entry]\nCategories=System;\nExec=plain", "id"),
            None
        );
    }
    #[test]
    fn terminal_names_and_desktop_file_ids() {
        let mut terminals = Terminals::default();
        for name in [
            "com.mitchellh.ghostty",
            "kitty",
            "org.kde.konsole",
            "org.gnome.Terminal",
            "org.gnome.Ptyxis",
            "foot",
            "Alacritty",
            "org.wezfurlong.wezterm",
        ] {
            assert!(terminals.has(name), "{name}");
        }
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("example.New.desktop"),
            "[Desktop Entry]\nCategories=TerminalEmulator;\nStartupWMClass=Other",
        )
        .unwrap();
        fs::write(
            dir.path().join("example.Plain.desktop"),
            "[Desktop Entry]\nCategories=Utility;",
        )
        .unwrap();
        Terminals::scan(dir.path(), &mut terminals.0);
        assert!(terminals.has("example.New"));
        assert!(terminals.has("Other"));
        assert!(!terminals.has("example.Plain"));
    }
}
