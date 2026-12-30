use super::{
    Target, Windows, contains, inside,
    ipc::{Ipc, Request, deadline},
    pair,
};
use serde_json::Value;

/// Niri gives the place of floating windows only. Tiled ones, which are most of them, stay unknown.
pub struct Niri(pub Ipc);

impl Windows for Niri {
    fn full(&self) -> bool {
        false
    }
    fn focused(&mut self) -> Target {
        let Some(reply) = self.0.ask(Request::Niri("FocusedWindow"), deadline()) else {
            return Target::Unknown;
        };
        match reply["Ok"].get("FocusedWindow") {
            Some(Value::Null) => Target::Nothing,
            Some(w) => app(w),
            None => Target::Unknown,
        }
    }
    fn at(&mut self, point: [i32; 2]) -> Target {
        self.floating(point).unwrap_or(Target::Unknown)
    }
}

fn app(w: &Value) -> Target {
    Target::app(&w["app_id"], &Value::Null)
}

impl Niri {
    fn floating(&mut self, point: [i32; 2]) -> Option<Target> {
        let end = deadline();
        let windows = self.0.ask(Request::Niri("Windows"), end)?;
        let windows = windows["Ok"]["Windows"].as_array()?;
        // Tiled windows have no position. Most clicks need no more IPC.
        if !windows.iter().any(|w| w["is_floating"] == true) {
            return None;
        }
        let outputs = self.0.ask(Request::Niri("Outputs"), end)?;
        let spaces = self.0.ask(Request::Niri("Workspaces"), end)?;
        let (name, rect) = outputs["Ok"]["Outputs"]
            .as_object()?
            .iter()
            .map(|(name, info)| (name, &info["logical"]))
            .find(|(_, rect)| contains(point, rect) == Some(true))?;
        let space = spaces["Ok"]["Workspaces"]
            .as_array()?
            .iter()
            .find(|s| s["is_active"] == true && s["output"].as_str() == Some(name))?;
        let mut hits = windows.iter().filter(|w| {
            let place = || {
                let [x, y] = pair(&w["layout"]["tile_pos_in_workspace_view"])?;
                let origin = [rect["x"].as_f64()? + x, rect["y"].as_f64()? + y];
                inside(point, origin, pair(&w["layout"]["tile_size"])?)
            };
            w["workspace_id"] == space["id"] && w["is_floating"] == true && place() == Some(true)
        });
        let first = hits.next()?;
        // Niri doesn't say which floating window is on top, except that the active one is.
        let top = std::iter::once(first).chain(hits).collect::<Vec<_>>();
        match top.as_slice() {
            [only] => Some(app(only)),
            several => several
                .iter()
                .find(|w| w["id"] == space["active_window_id"])
                .map(|w| app(w)),
        }
    }
}
