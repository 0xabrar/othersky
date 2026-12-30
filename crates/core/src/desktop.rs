//! Which desktop this is, and what othersky can do on it.
use std::ffi::OsString;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Desktop {
    X11,
    Gnome,
    Kde,
    Hyprland,
    Sway,
    Niri,
    /// Wayland, but not one we know.
    Other,
}
impl Desktop {
    pub fn current() -> Self {
        Self::detect(|name| std::env::var_os(name))
    }
    /// Under Wayland there is nearly always an X11 display too, for older apps. So Wayland is
    /// looked for first, and a compositor's own socket counts for more than its name.
    pub fn detect(env: impl Fn(&str) -> Option<OsString>) -> Self {
        let set = |name| env(name).is_some_and(|v| !v.is_empty());
        if !set("WAYLAND_DISPLAY") && !set("WAYLAND_SOCKET") {
            return Self::X11;
        }
        for (name, desktop) in [
            ("HYPRLAND_INSTANCE_SIGNATURE", Self::Hyprland),
            ("NIRI_SOCKET", Self::Niri),
            ("SWAYSOCK", Self::Sway),
        ] {
            if set(name) {
                return desktop;
            }
        }
        let names = env("XDG_CURRENT_DESKTOP").unwrap_or_default();
        let names = names.to_string_lossy().to_ascii_lowercase();
        names
            .split(':')
            .find_map(|name| match name {
                "gnome" | "gnome-classic" => Some(Self::Gnome),
                "kde" => Some(Self::Kde),
                "hyprland" => Some(Self::Hyprland),
                "sway" => Some(Self::Sway),
                "niri" => Some(Self::Niri),
                _ => None,
            })
            .unwrap_or(Self::Other)
    }
    pub fn wayland(self) -> bool {
        self != Self::X11
    }
}

/// What works here, found out by trying and never taken from the desktop's name. The interface and
/// the words sent to Skydive go by this alone.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Abilities {
    /// Skydive may use the mouse and keyboard. False when the person only allowed it to look.
    pub input: bool,
    /// We notice when the person moves the mouse, so it is theirs at once.
    pub sees_person: bool,
    /// Real key presses can be identified and kept from the app underneath the question.
    pub tab_confirm: bool,
    /// We know which app is under a click or gets a key, so terminals can be left alone.
    pub knows_windows: bool,
}
impl Abilities {
    pub const X11: Self = Self {
        input: true,
        sees_person: true,
        tab_confirm: true,
        knows_windows: true,
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(vars: &[(&str, &str)]) -> Desktop {
        Desktop::detect(|name| {
            vars.iter()
                .find(|(n, _)| *n == name)
                .map(|(_, v)| (*v).into())
        })
    }
    #[test]
    fn finds_the_desktop() {
        use Desktop::*;
        let wayland = ("WAYLAND_DISPLAY", "wayland-0");
        for (vars, desktop) in [
            (&[("DISPLAY", ":0")][..], X11),
            (&[("DISPLAY", ":0"), ("XDG_CURRENT_DESKTOP", "GNOME")], X11),
            (&[("WAYLAND_DISPLAY", ""), ("DISPLAY", ":0")], X11),
            (&[wayland, ("DISPLAY", ":0")], Other),
            (&[wayland, ("XDG_CURRENT_DESKTOP", "ubuntu:GNOME")], Gnome),
            (&[wayland, ("XDG_CURRENT_DESKTOP", "KDE")], Kde),
            (&[wayland, ("NIRI_SOCKET", "/run/niri")], Niri),
            (&[wayland, ("SWAYSOCK", "/run/sway")], Sway),
            (
                &[
                    wayland,
                    ("XDG_CURRENT_DESKTOP", "GNOME"),
                    ("HYPRLAND_INSTANCE_SIGNATURE", "a"),
                ],
                Hyprland,
            ),
        ] {
            assert_eq!(found(vars), desktop, "{vars:?}");
        }
    }
}
