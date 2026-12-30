use super::first;
use othersky_core::{Axis, Draw, Rgba, Shape, Spot};
use serde_json::Value;

fn colour(s: &str) -> Rgba {
    let name = s.trim().to_ascii_lowercase();
    match name.as_str() {
        "red" => [1., 0.25, 0.25, 0.92],
        "green" => [0.20, 0.85, 0.45, 0.92],
        "blue" => [0.25, 0.58, 1., 0.92],
        "yellow" => [1., 0.85, 0.15, 0.92],
        "orange" => [1., 0.55, 0.15, 0.92],
        "purple" => [0.72, 0.35, 1., 0.92],
        "pink" => [1., 0.42, 0.72, 0.92],
        "magenta" => [0.95, 0.30, 0.85, 0.92],
        "white" => [1., 1., 1., 0.95],
        "black" => [0.08, 0.08, 0.10, 0.90],
        "gray" | "grey" => [0.65, 0.68, 0.72, 0.88],
        "primary" => [0.25, 0.75, 1., 0.95],
        "secondary" => [0.95, 0.65, 0.20, 0.90],
        _ => {
            let mut rgba = [0., 0., 0., 0.92];
            if let Some(hex) = name
                .strip_prefix('#')
                .filter(|h| matches!(h.len(), 6 | 8) && h.bytes().all(|b| b.is_ascii_hexdigit()))
            {
                for (i, c) in rgba.iter_mut().take(hex.len() / 2).enumerate() {
                    *c = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap_or_default() as f32
                        / 255.;
                }
                rgba
            } else {
                [0.15, 0.88, 0.95, 0.92]
            }
        }
    }
}
fn axis(v: &Value) -> Option<Axis> {
    let (n, step) = if let Some(n) = v.get("relative") {
        (n, true)
    } else if let Some(n) = v.get("absolute") {
        (n, false)
    } else {
        (
            v,
            v.as_str().is_some_and(|s| s.trim().starts_with(['+', '-'])),
        )
    };
    let n = n.as_f64().or_else(|| n.as_str()?.trim().parse().ok())?;
    (n.abs() <= 1_000_000.).then_some(if step {
        Axis::By(n as f32)
    } else {
        Axis::At(n as f32)
    })
}
fn spot(v: &Value) -> Option<Spot> {
    match v {
        Value::String(s) => {
            let (x, y) = s.split_once(',')?;
            Some([axis(&x.into())?, axis(&y.into())?])
        }
        Value::Array(a) if a.len() == 2 => Some([axis(&a[0])?, axis(&a[1])?]),
        Value::Object(_) => Some([axis(&v["x"])?, axis(&v["y"])?]),
        _ => None,
    }
}
fn absolute(p: Spot, last: Option<[f32; 2]>) -> Option<[f32; 2]> {
    let mut out = [0.; 2];
    for i in 0..2 {
        out[i] = match p[i] {
            Axis::At(n) => n,
            Axis::By(n) => last?[i] + n,
            Axis::Stay => return None,
        };
        if out[i].abs() > 1_000_000. {
            return None;
        }
    }
    Some(out)
}
pub(super) fn point(v: &Value) -> Option<[f32; 2]> {
    absolute(spot(v)?, None)
}
fn rectangle(v: &Value) -> Option<[f32; 4]> {
    let ([x, y], [w, h]) = if let (Some(origin), Some(size)) = (v.get("origin"), v.get("size")) {
        let dims = if size.is_object() {
            absolute([axis(&size["width"])?, axis(&size["height"])?], None)?
        } else {
            point(size)?
        };
        (point(origin)?, dims)
    } else if let (Some(from), Some(to)) = (v.get("from"), v.get("to")) {
        let p = point(from)?;
        let end = absolute(spot(to)?, Some(p))?;
        (p, [end[0] - p[0], end[1] - p[1]])
    } else {
        let dim = |keys: [&str; 3], fallback| {
            keys.iter()
                .find_map(|k| v[*k].as_f64())
                .unwrap_or(fallback)
                .clamp(-1e6, 1e6) as f32
        };
        (
            point(v)?,
            [
                dim(["width_px", "w", "width"], 120.),
                dim(["height_px", "h", "height"], 60.),
            ],
        )
    };
    Some([x.min(x + w), y.min(y + h), w.abs(), h.abs()])
}
fn shape(kind: &str, v: &Value) -> Option<Draw> {
    let style = &v["style"];
    let colour = first(style, &["color", "stroke", "fill"])
        .or_else(|| first(v, &["color", "stroke", "fill", "tint"]))
        .map(colour);
    let width = style["width"]
        .as_f64()
        .or_else(|| v["stroke_width"].as_f64())
        .or_else(|| {
            if v["height"].is_null() {
                v["width"].as_f64()
            } else {
                None
            }
        })
        .unwrap_or(4.)
        .clamp(2., 512.) as f32;
    let mut label = first(v, &["label", "title", "text", "label_text"]).map(String::from);
    let shape = match kind {
        "rect" | "box" => Shape::Box(rectangle(v)?),
        "fill" => Shape::Filled(rectangle(v)?),
        "platter" => Shape::Platter(rectangle(v)?),
        "line" => {
            let end = |k: &str, x: &str, y: &str| match v.get(k) {
                Some(p) => point(p),
                None => absolute([axis(&v[x])?, axis(&v[y])?], None),
            };
            Shape::Line(vec![end("from", "x1", "y1")?, end("to", "x2", "y2")?])
        }
        "angle" | "polyline" => {
            let mut path = vec![];
            for p in v.get("points").unwrap_or(&v["ink"]["points"]).as_array()? {
                path.push(absolute(spot(p)?, path.last().copied())?)
            }
            if path.len() < 2 {
                return None;
            }
            Shape::Line(path)
        }
        "circle" | "arc" => {
            let centre = point(v.get("center").unwrap_or(v))?;
            let radius = v["radius"].as_f64().unwrap_or(30.) as f32;
            if radius <= 0. || radius > 1e6 {
                return None;
            }
            if kind == "circle" {
                Shape::Circle { centre, radius }
            } else {
                let from = v["start_degrees"].as_f64().unwrap_or(0.) as f32;
                let to = v["end_degrees"].as_f64().unwrap_or(180.) as f32;
                if from.abs() > 720. || to.abs() > 720. {
                    return None;
                }
                Shape::Arc {
                    centre,
                    radius,
                    from,
                    to,
                }
            }
        }
        "text" | "label" | "text1" => Shape::Text {
            at: point(v.get("at").or_else(|| v.get("origin")).unwrap_or(v))?,
            text: label.take()?,
            size: v["size"].as_f64().unwrap_or(22.).max(1.) as f32,
        },
        _ => return None,
    };
    let id = v
        .get("drawing_id")
        .filter(|v| !v.is_null())
        .map(Value::to_string);
    Some(Draw::Shape {
        id,
        shape,
        colour,
        width,
        label,
    })
}
pub(super) fn parse(kind: &str, v: &Value, frame: Option<[u32; 2]>) -> Option<Draw> {
    let short = kind.rsplit('.').next()?;
    let tool = match short {
        "clear" => return Some(Draw::Clear),
        "ink" => match v.get("tool") {
            None => "pen",
            Some(t) => t.as_str()?,
        },
        "text"
            if !matches!(
                kind,
                "annotation.text" | "annotations.text" | "drawing.text"
            ) =>
        {
            return None;
        }
        "text1" if v["points"].is_array() => short,
        "bg" => short,
        "eraser" | "pen" | "pen2" | "pen3" | "pen4" | "pen5" | "pen6" | "pen7" => short,
        _ => return shape(short, v),
    };
    let size = match v.get("size") {
        None => None,
        Some(n) => {
            let n = n.as_f64()? as f32;
            if !n.is_finite() || n <= 0. || frame.is_some_and(|[w, h]| n > 2. * w.max(h) as f32) {
                return None;
            }
            Some(n)
        }
    };
    let colour = v["color"].as_str().map(colour);
    if tool == "bg" {
        // "on" and "off" stand around the words it is for. "text" is for the words already there.
        let ahead = matches!(v["gesture"].as_str(), Some("on" | "off"));
        return Some(Draw::Backing { colour, ahead });
    }
    let points = match v.get("points") {
        None if tool == "text1" => vec![],
        Some(p) => p.as_array()?.iter().map(spot).collect::<Option<Vec<_>>>()?,
        _ => return None,
    };
    if tool == "text1" {
        let raw = v["text"].as_str()?;
        let label = raw.strip_prefix("@label ");
        let text = label.unwrap_or(raw);
        if text.trim().is_empty() || text.contains('\0') || raw.len() > 65536 {
            return None;
        }
        return Some(Draw::Text {
            text: text.into(),
            at: points.first().copied(),
            label: label.is_some(),
            size,
            colour,
        });
    }
    if points.is_empty() {
        return None;
    }
    if tool == "eraser" {
        return Some(Draw::Erase { points, size });
    }
    let pen = match tool {
        "pen" => 1,
        "pen2" => 2,
        "pen3" => 3,
        "pen4" => 4,
        "pen5" => 5,
        "pen6" => 6,
        "pen7" => 7,
        _ => return None,
    };
    Some(Draw::Stroke {
        pen,
        points,
        size,
        colour,
    })
}
