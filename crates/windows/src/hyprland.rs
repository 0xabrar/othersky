use super::{
    Target, Windows, inside,
    ipc::{Ipc, Request::Hypr, deadline},
    pair,
};
use serde_json::Value;
use std::cmp::Reverse;

pub struct Hyprland(pub Ipc);
impl Windows for Hyprland {
    fn focused(&mut self) -> Target {
        match self.0.ask(Hypr("j/activewindow"), deadline()) {
            Some(w) if w.as_object().is_some_and(|o| o.is_empty()) => Target::Nothing,
            Some(w) => app(&w),
            None => Target::Unknown,
        }
    }
    fn at(&mut self, point: [i32; 2]) -> Target {
        let end = deadline();
        let Some(monitors) = self.0.ask(Hypr("j/monitors"), end) else {
            return Target::Unknown;
        };
        let Some(clients) = self.0.ask(Hypr("j/clients"), end) else {
            return Target::Unknown;
        };
        at(&monitors, &clients, point).unwrap_or(Target::Unknown)
    }
}

fn app(w: &Value) -> Target {
    Target::app(&w["class"], &w["initialClass"])
}

fn at(monitors: &Value, clients: &Value, point: [i32; 2]) -> Option<Target> {
    let monitors = monitors.as_array()?;
    if monitors.is_empty() {
        return None;
    }
    let mut best = None;
    for w in clients.as_array()? {
        if !w["mapped"].as_bool()?
            || w["hidden"].as_bool()?
            || !inside(point, pair(&w["at"])?, pair(&w["size"])?)?
        {
            continue;
        }
        // Mapped clients on other workspaces still have screen coordinates.
        let id = w["workspace"]["id"].as_i64()?;
        let monitor = monitors
            .iter()
            .find(|m| m["id"].as_i64().is_some() && m["id"] == w["monitor"])?;
        let special = id != 0 && monitor["specialWorkspace"]["id"].as_i64() == Some(id);
        let pinned = w["pinned"].as_bool()?;
        if !special && !pinned && monitor["activeWorkspace"]["id"].as_i64()? != id {
            continue;
        }
        let history = w["focusHistoryID"].as_i64()?;
        let recent = Reverse(u64::try_from(history).unwrap_or(u64::MAX));
        let rank = (
            special,
            pinned,
            w["fullscreen"].as_i64()? >= 2,
            w["floating"].as_bool()?,
            recent,
        );
        if best.as_ref().is_none_or(|(old, _)| rank >= *old) {
            best = Some((rank, w));
        }
    }
    Some(best.map_or(Target::Nothing, |(_, w)| app(w)))
}
