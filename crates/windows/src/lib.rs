//! Which app is under a click, and which one gets the keys.
mod terminals;
pub use terminals::Terminals;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// An app, by its window class or app id.
    App(String),
    /// Nothing that takes input, such as the desktop's background.
    Nothing,
    /// The desktop didn't say.
    Unknown,
}

/// Asked right before each click and key, so it must answer in a few milliseconds.
pub trait Windows: Send {
    /// True when both keys and clicks can be checked. Only then promise terminal protection.
    fn full(&self) -> bool {
        true
    }
    fn focused(&mut self) -> Target;
    /// In desktop pixels.
    fn at(&mut self, point: [i32; 2]) -> Target;
}

/// None means this desktop has no window provider. Once open, a missed reply is Unknown.
pub fn open(desktop: Desktop) -> Option<Box<dyn Windows>> {
    if desktop == Desktop::Kde {
        return kwin::open();
    }
    Some(provider(desktop, socket(desktop)?))
}

/// Where Hyprland's pointer is right now. Its cursor events can be a frame late.
pub fn hyprland_pointer() -> Option<[i32; 2]> {
    let at = Ipc::new(socket(Desktop::Hyprland)?)
        .ask(ipc::Request::Hypr("j/cursorpos"), ipc::deadline())?;
    Some([
        at["x"].as_i64()?.try_into().ok()?,
        at["y"].as_i64()?.try_into().ok()?,
    ])
}

fn socket(desktop: Desktop) -> Option<PathBuf> {
    let path: PathBuf = match desktop {
        Desktop::Sway => env::var_os("SWAYSOCK")
            .or_else(|| env::var_os("I3SOCK"))?
            .into(),
        Desktop::Niri => env::var_os("NIRI_SOCKET")?.into(),
        Desktop::Hyprland => {
            let signature = env::var_os("HYPRLAND_INSTANCE_SIGNATURE")?;
            if signature.is_empty() || Path::new(&signature).file_name()? != signature {
                return None;
            }
            PathBuf::from(env::var_os("XDG_RUNTIME_DIR")?)
                .join("hypr")
                .join(signature)
                .join(".socket.sock")
        }
        // GNOME Shell restricts Introspect.GetWindows to portal services.
        _ => return None,
    };
    path.is_absolute().then_some(path)
}

mod hyprland;
mod ipc;
mod kwin;
pub use kwin::{KwinFocus, kwin_focus};
mod niri;
mod sway;

use ipc::Ipc;
use othersky_core::Desktop;
use serde_json::Value;
use std::{
    env,
    path::{Path, PathBuf},
};

fn provider(desktop: Desktop, path: PathBuf) -> Box<dyn Windows> {
    let ipc = Ipc::new(path);
    match desktop {
        Desktop::Sway => Box::new(sway::Sway(ipc)),
        Desktop::Hyprland => Box::new(hyprland::Hyprland(ipc)),
        Desktop::Niri => Box::new(niri::Niri(ipc)),
        _ => unreachable!(),
    }
}

impl Target {
    fn app(id: &Value, fallback: &Value) -> Self {
        [id, fallback]
            .iter()
            .filter_map(|id| id.as_str())
            .find(|id| !id.trim().is_empty())
            .map_or(Self::Unknown, |id| Self::App(id.to_owned()))
    }
}

fn pair(v: &Value) -> Option<[f64; 2]> {
    Some([v[0].as_f64()?, v[1].as_f64()?])
}

fn contains(point: [i32; 2], rect: &Value) -> Option<bool> {
    inside(
        point,
        [rect["x"].as_f64()?, rect["y"].as_f64()?],
        [rect["width"].as_f64()?, rect["height"].as_f64()?],
    )
}

fn inside([x, y]: [i32; 2], [l, t]: [f64; 2], [w, h]: [f64; 2]) -> Option<bool> {
    if w <= 0. || h <= 0. {
        return None;
    }
    Some((l..l + w).contains(&f64::from(x)) && (t..t + h).contains(&f64::from(y)))
}

#[cfg(test)]
mod tests;
