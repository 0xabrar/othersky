use super::{
    Target, Windows, contains,
    ipc::{Ipc, Request, deadline},
};
use serde_json::Value;

pub struct Sway(pub Ipc);
impl Windows for Sway {
    fn focused(&mut self) -> Target {
        self.lookup(None)
    }
    fn at(&mut self, point: [i32; 2]) -> Target {
        self.lookup(Some(point))
    }
}

impl Sway {
    fn lookup(&mut self, point: Option<[i32; 2]>) -> Target {
        let Some(tree) = self.0.ask(Request::Tree, deadline()) else {
            return Target::Unknown;
        };
        if tree["type"] != "root" {
            return Target::Unknown;
        }
        visit(&tree, point).map_or(Target::Unknown, |(_, target)| target)
    }
}

fn visit(node: &Value, point: Option<[i32; 2]>) -> Option<(bool, Target)> {
    // A floating window can extend onto another output. Finish looking for
    // floats across the whole tree before accepting a tiled hit.
    let mut best = Target::Nothing;
    for key in ["floating_nodes", "nodes"] {
        for child in node[key].as_array()?.iter().rev() {
            let (floating, target) = visit(child, point)?;
            if target == Target::Nothing {
                continue;
            }
            if floating || key == "floating_nodes" {
                return Some((true, target));
            }
            if best == Target::Nothing {
                best = target;
            }
        }
    }
    match node["type"].as_str()? {
        "root" | "output" | "workspace" => return Some((false, best)),
        "con" | "floating_con" if !node["nodes"].as_array()?.is_empty() => {
            return Some((false, best));
        }
        "con" | "floating_con" => (),
        _ => return None,
    }
    // Only views have visible. It excludes inactive workspaces, hidden tabs and the scratchpad.
    let hit = match point {
        Some(point) => node["visible"].as_bool()? && contains(point, &node["rect"])?,
        None => node["focused"].as_bool()?,
    };
    if hit {
        best = Target::app(&node["app_id"], &node["window_properties"]["class"]);
    }
    Some((false, best))
}
