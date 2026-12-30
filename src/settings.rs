use crate::keys::Pair;
use anyhow::{Context, Result};
use othersky_core::{APP_ID, exe};
use othersky_desktops::Picker;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    env,
    fs::{self, OpenOptions},
    io::Write,
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
};

/// What the launcher and the startup entry were called before. Only [`Settings::autostart`] and
/// install.py still look for it.
const OLD_ENTRY: &str = "othersky.desktop";

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    System,
    Light,
    Dark,
}
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Speed {
    Easy,
    Balanced,
    Fastest,
}
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Thinking {
    None,
    Low,
    Medium,
    High,
}
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Place {
    pub x: f32,
    pub y: f32,
    pub display: String,
}
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub toggle_shortcut: String,
    pub mute_shortcut: String,
    pub voice_start: bool,
    pub start_phrase: String,
    pub stop_phrase: String,
    pub quiet_minutes: Option<u8>,
    pub show_when_off: bool,
    pub microphone: String,
    pub speaker: String,
    pub screens: Vec<String>,
    pub share_computer_sound: bool,
    pub reply_size: u8,
    pub read_aloud: bool,
    pub mouse_speed: Speed,
    pub thinking: Thinking,
    pub planner: bool,
    pub instructions: String,
    pub open_at_login: bool,
    pub theme: Theme,
    pub sky: Place,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            toggle_shortcut: String::new(),
            mute_shortcut: String::new(),
            voice_start: false,
            start_phrase: "start othersky".into(),
            stop_phrase: "stop othersky".into(),
            quiet_minutes: Some(3),
            show_when_off: true,
            microphone: String::new(),
            speaker: String::new(),
            screens: vec![],
            share_computer_sound: false,
            reply_size: 20,
            read_aloud: false,
            mouse_speed: Speed::Balanced,
            thinking: Thinking::Low,
            planner: false,
            instructions: String::new(),
            open_at_login: true,
            theme: Theme::System,
            sky: Place {
                x: 0.5,
                y: 0.01,
                display: String::new(),
            },
        }
    }
}
impl Settings {
    /// Someone who already has othersky keeps the shortcuts that every install used to start with.
    fn before() -> Self {
        Self {
            toggle_shortcut: "Ctrl+Alt+A".into(),
            mute_shortcut: "Ctrl+Alt+M".into(),
            ..Self::default()
        }
    }
    pub fn load(dir: &Path, previous_install: bool) -> Self {
        match fs::read(dir.join("settings.json")) {
            Ok(data) => Self::parse(&data),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let mut s = if previous_install {
                    Self::before()
                } else {
                    Self::default()
                };
                s.open_at_login = dir
                    .parent()
                    .is_some_and(|base| base.join(format!("autostart/{APP_ID}.desktop")).is_file());
                let _ = s.save(dir);
                s
            }
            Err(_) => Self::before(),
        }
    }
    pub fn shortcuts(&self) -> Pair {
        [self.toggle_shortcut.clone(), self.mute_shortcut.clone()]
    }
    pub fn parse(data: &[u8]) -> Self {
        let mut s = Self::before();
        if let Ok(Value::Object(map)) = serde_json::from_slice(data) {
            for (k, v) in map {
                let mut next = serde_json::to_value(&s).unwrap();
                if next.get(&k).is_none() {
                    continue;
                }
                next[&k] = match (k.as_str(), v.as_u64()) {
                    ("replySize", Some(16)) => 17.into(),
                    ("replySize", Some(18)) => 20.into(),
                    ("replySize", Some(21)) => 24.into(),
                    _ => v,
                };
                if let Ok(t) = serde_json::from_value::<Self>(next)
                    && matches!(t.quiet_minutes, None | Some(1 | 3 | 10))
                    && matches!(t.reply_size, 17 | 20 | 24)
                    && t.start_phrase.chars().count() <= 40
                    && t.stop_phrase.chars().count() <= 40
                    && t.instructions.chars().count() <= 4000
                    && crate::keys::valid_shortcut(&t.toggle_shortcut)
                    && crate::keys::valid_shortcut(&t.mute_shortcut)
                    && t.screens.len() <= 16
                    && t.microphone.len() <= 300
                    && t.speaker.len() <= 300
                    && (0.0..=1.0).contains(&t.sky.x)
                    && (0.0..=1.0).contains(&t.sky.y)
                {
                    s = t
                }
            }
        }
        s
    }
    pub fn chosen(&self, connected: impl Fn(&str) -> bool) -> Option<&String> {
        self.screens.iter().find(|id| connected(id))
    }
    pub fn options(
        &self,
        picker: Picker,
        screens: &[crate::place::Screen],
    ) -> othersky_core::Options {
        use othersky_core::{Options, Pace, Share, Thinking as Effort};
        Options {
            microphone: self.microphone.clone(),
            speaker: self.speaker.clone(),
            share: match picker {
                Picker::Desktop(_) => Share::Primary,
                Picker::Person => self
                    .chosen(|id| screens.iter().any(|s| s.id == id))
                    .map_or(Share::Primary, |id| Share::One(id.clone())),
            },
            computer_sound: self.share_computer_sound,
            read_aloud: self.read_aloud,
            pace: match self.mouse_speed {
                Speed::Easy => Pace::Easy,
                Speed::Balanced => Pace::Balanced,
                Speed::Fastest => Pace::Fastest,
            },
            thinking: match self.thinking {
                Thinking::None => Effort::None,
                Thinking::Low => Effort::Low,
                Thinking::Medium => Effort::Medium,
                Thinking::High => Effort::High,
            },
            planner: self.planner,
            instructions: self.instructions.clone(),
            quiet_minutes: self.quiet_minutes,
            phrases: self
                .voice_start
                .then(|| [self.start_phrase.clone(), self.stop_phrase.clone()]),
        }
    }
    pub fn config() -> Result<PathBuf> {
        private_dir("XDG_CONFIG_HOME", ".config")
    }
    /// Sign-in and the voice model live here.
    pub fn state() -> Result<PathBuf> {
        private_dir("XDG_STATE_HOME", ".local/state")
    }
    pub fn save(&self, dir: &Path) -> Result<()> {
        let tmp = dir.join("settings.tmp");
        let mut f = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .mode(0o600)
            .open(&tmp)?;
        f.set_permissions(fs::Permissions::from_mode(0o600))?;
        f.write_all(&serde_json::to_vec_pretty(self)?)?;
        f.sync_all()?;
        fs::rename(tmp, dir.join("settings.json"))?;
        Ok(())
    }
    pub fn autostart(&self, dir: &Path) -> Result<()> {
        let folder = dir.parent().unwrap().join("autostart");
        let path = folder.join(format!("{APP_ID}.desktop"));
        let exe = exe()
            .display()
            .to_string()
            .replace('%', "%%")
            .replace('"', "\\\"");
        // One left from before the new name would open it twice, or after it was switched off.
        let old = folder.join(OLD_ENTRY);
        if fs::read_to_string(&old).is_ok_and(|t| t.contains(&format!("Exec=\"{exe}\""))) {
            fs::remove_file(old)?
        }
        if self.open_at_login {
            fs::create_dir_all(folder)?;
            fs::write(
                path,
                format!(
                    "[Desktop Entry]\nType=Application\nName=Othersky\nExec=\"{exe}\" --login\nTerminal=false\n"
                ),
            )?;
        } else if path.exists() {
            fs::remove_file(path)?
        }
        Ok(())
    }
}
fn private_dir(variable: &str, fallback: &str) -> Result<PathBuf> {
    let dir = env::var_os(variable)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(fallback)))
        .context("No home directory")?
        .join("othersky");
    fs::create_dir_all(&dir)?;
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))?;
    Ok(dir)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn first_launch_matches_the_installed_login_entry() {
        for installed in [false, true] {
            let root = tempfile::tempdir().unwrap();
            let dir = root.path().join("othersky");
            fs::create_dir(&dir).unwrap();
            if installed {
                Settings::default().autostart(&dir).unwrap();
            }
            let mut prefs = Settings::load(&dir, false);
            assert_eq!(prefs.open_at_login, installed);
            prefs.open_at_login = !installed;
            prefs.save(&dir).unwrap();
            assert_eq!(Settings::load(&dir, true).open_at_login, !installed);
            fs::remove_file(dir.join("settings.json")).unwrap();
            assert_eq!(Settings::load(&dir, true).open_at_login, installed);
        }
    }
    #[test]
    fn only_a_new_install_starts_without_shortcuts() {
        let old = ["Ctrl+Alt+A", "Ctrl+Alt+M"].map(String::from);
        let none = [String::new(), String::new()];
        let dir = env::temp_dir().join(format!("othersky-load-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("settings.json");
        assert_eq!(Settings::load(&dir, false).shortcuts(), none);
        assert_eq!(Settings::load(&dir, true).shortcuts(), none);
        fs::remove_file(&file).unwrap();
        assert_eq!(Settings::load(&dir, true).shortcuts(), old);
        assert_eq!(Settings::load(&dir, false).shortcuts(), old);
        for (saved, expected) in [
            (r#"{"theme":"dark"}"#, old.clone()),
            (
                r#"{"toggleShortcut":"Super+K","muteShortcut":"F9"}"#,
                ["Super+K", "F9"].map(String::from),
            ),
            (r#"{"toggleShortcut":"","muteShortcut":""}"#, none),
            (r#"{"toggleShortcut":""}"#, [String::new(), old[1].clone()]),
        ] {
            fs::write(&file, saved).unwrap();
            assert_eq!(Settings::load(&dir, false).shortcuts(), expected);
            assert_eq!(fs::read_to_string(&file).unwrap(), saved);
        }
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn the_startup_entry_replaces_the_one_with_the_old_name() {
        let root = env::temp_dir().join(format!("othersky-login-{}", std::process::id()));
        let folder = root.join("autostart");
        fs::create_dir_all(&folder).unwrap();
        let (old, new) = (
            folder.join("othersky.desktop"),
            folder.join("org.othersky.Othersky.desktop"),
        );
        let ours = format!("[Desktop Entry]\nExec=\"{}\" --login\n", exe().display());
        let mut prefs = Settings::default();
        for on in [true, false] {
            fs::write(&old, &ours).unwrap();
            prefs.open_at_login = on;
            prefs.autostart(&root.join("othersky")).unwrap();
            assert_eq!((old.exists(), new.exists()), (false, on));
        }
        fs::write(&old, "[Desktop Entry]\nExec=/opt/other --login\n").unwrap();
        prefs.autostart(&root.join("othersky")).unwrap();
        assert!(old.exists());
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn malformed_shortcut_cannot_disable_start() {
        let prefs = Settings::parse(br#"{"toggleShortcut":"A","muteShortcut":""}"#);
        assert_eq!(prefs.toggle_shortcut, "Ctrl+Alt+A");
        assert_eq!(prefs.mute_shortcut, "");
    }
    #[test]
    fn old_sizes_follow_the_same_choice_and_planning_is_opt_in() {
        for (old, new) in [(16, 17), (18, 20), (21, 24)] {
            for v in [old, new] {
                let data = serde_json::json!({"replySize":v, "planner": true});
                let prefs = Settings::parse(data.to_string().as_bytes());
                assert_eq!(prefs.reply_size, new);
                assert!(prefs.options(Picker::Person, &[]).planner);
            }
        }
        assert!(!Settings::default().options(Picker::Person, &[]).planner);
    }
    #[test]
    fn first_connected_preference_returns_when_plugged_back_in() {
        let prefs = Settings::parse(br#"{"screens":["DP-1","DP-3"]}"#);
        assert_eq!(
            prefs.chosen(|id| id == "DP-3").map(String::as_str),
            Some("DP-3")
        );
        assert_eq!(prefs.chosen(|_| false), None);
        assert_eq!(prefs.chosen(|_| true).map(String::as_str), Some("DP-1"));
        assert_eq!(
            prefs.options(Picker::Person, &[]).share,
            othersky_core::Share::Primary
        );
    }
    #[test]
    fn damage_is_local() {
        let s=Settings::parse(br#"{"replySize":19,"instructions":"hello","sky":{"display":"","x":9,"y":1},"theme":"dark","quietMinutes":null}"#);
        assert_eq!(s.reply_size, 20);
        assert_eq!(s.instructions, "hello");
        assert_eq!(s.sky.x, 0.5);
        assert_eq!(s.theme, Theme::Dark);
        assert_eq!(s.quiet_minutes, None);
        assert!(Settings::parse(b"{").show_when_off);
    }
}
