//! Per-session overlay. Note coordinates are global desktop pixels. Raster
//! coordinates and damage are local to the shared screen.
mod math;
mod place;
mod raster;
use anyhow::{Context, Result, ensure};
pub use math::{Formula, Picture, Run};
use othersky_core::{Axis, Draw, Layout, Rgba, Shape, Spot};
pub use place::{Bounds, place};
pub use raster::Raster;
use raster::{Mark, Surface};

pub struct Note {
    pub id: u64,
    pub text: String,
    pub runs: Vec<Run>,
    pub at: [f32; 2],
    /// Whether Skydive said where. Otherwise the app keeps it by the sky, and `at` is the middle of the screen.
    pub placed: bool,
    pub label: bool,
    pub size: Option<f32>,
    pub colour: Rgba,
    pub backing: Rgba,
    /// Skydive chose the backing. Otherwise it follows from the colour of the words.
    painted: bool,
    measured: Option<Bounds>,
}

fn luminance([r, g, b, _]: Rgba) -> f32 {
    let linear = |v: f32| {
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
}
fn contrast(fg: Rgba, bg: Rgba) -> f32 {
    let mixed = std::array::from_fn(|i| fg[i] * fg[3] + bg[i] * (1. - fg[3]));
    let a = luminance(mixed) + 0.05;
    let b = luminance(bg) + 0.05;
    a.max(b) / a.min(b)
}
const DARK: Rgba = [0.035, 0.035, 0.045, 1.];
const BLACK: Rgba = [0., 0., 0., 1.];
const WHITE: Rgba = [1.; 4];
fn backing(colour: Rgba) -> Rgba {
    let [r, g, b, _] = colour;
    for fg in [colour, [r, g, b, 1.]] {
        for bg in [DARK, WHITE, BLACK] {
            if contrast(fg, bg) >= 4.5 {
                return bg;
            }
        }
    }
    BLACK
}

impl Note {
    /// Preserve the requested alpha in colour. Some translucent colours
    /// cannot reach 4.5:1 on any backing without increasing opacity.
    pub fn foreground(&self) -> Rgba {
        let mut fg = self.colour;
        if self.painted {
            // Large words stay readable from 3:1. Below that the asked-for backing wins, and the
            // words turn dark or white.
            fg[3] = 1.;
            return if contrast(fg, self.backing) >= 3. {
                fg
            } else if contrast(DARK, self.backing) > contrast(WHITE, self.backing) {
                DARK
            } else {
                WHITE
            };
        }
        if contrast(fg, self.backing) < 4.5 {
            fg[3] = 1.
        }
        fg
    }
}

#[derive(Default)]
pub struct Changes {
    pub notes: bool,
    /// Left, top, width and height of the pixels that changed.
    pub damage: Option<[u32; 4]>,
}

struct Annotation {
    id: Option<String>,
    mark: Option<Mark>,
    note: Option<u64>,
}

#[derive(Default)]
enum Replies {
    #[default]
    Empty,
    One(u64),
    Many,
}

pub struct Canvas {
    layout: Layout,
    surface: Option<Surface>,
    notes: Vec<Note>,
    shapes: Vec<Annotation>,
    // Slot zero is the eraser and slot eight is text.
    origins: [Option<[f32; 2]>; 9],
    replies: Replies,
    replace: Option<u64>,
    /// Asked for in this request, so it also holds for an answer drawn after it.
    paint: Option<Rgba>,
    serial: u64,
}

fn resolve(spot: Spot, origin: Option<[f32; 2]>) -> Result<[f32; 2]> {
    let mut point = [0.; 2];
    for (i, axis) in spot.into_iter().enumerate() {
        point[i] = match axis {
            Axis::At(n) => n,
            Axis::Stay => origin.context("Missing origin")?[i],
            Axis::By(n) => origin.context("Missing origin")?[i] + n,
        };
        ensure!(point[i].abs() <= 1e6, "Invalid point");
    }
    Ok(point)
}

impl Canvas {
    pub fn new(layout: Layout) -> Self {
        Self {
            surface: Surface::new(&layout),
            layout,
            notes: vec![],
            shapes: vec![],
            origins: [None; 9],
            replies: Replies::Empty,
            replace: None,
            paint: None,
            serial: 0,
        }
    }
    /// Only the next plain answer can supersede a single previous reply.
    /// Multi-note instructions and labels can span many requests.
    pub fn begin_request(&mut self) {
        self.paint = None;
        self.replace = match std::mem::take(&mut self.replies) {
            Replies::One(id) => Some(id),
            _ => None,
        }
    }
    pub fn text(&self) -> &[Note] {
        &self.notes
    }
    pub fn pixels(&self) -> Option<Raster<'_>> {
        Some(self.surface.as_ref()?.raster())
    }
    /// Call after layout so the eraser hits the actual card, including wrapping.
    pub fn measured(&mut self, id: u64, bounds: Bounds) {
        if bounds.iter().all(|v| v.is_finite())
            && bounds[2] >= 0.
            && bounds[3] >= 0.
            && let Some(note) = self.notes.iter_mut().find(|n| n.id == id)
        {
            note.measured = Some(bounds);
        }
    }

    fn note(
        &self,
        text: &str,
        point: Option<[f32; 2]>,
        label: bool,
        size: Option<f32>,
        colour: Rgba,
    ) -> Result<Note> {
        ensure!(
            !text.trim().is_empty() && !text.contains('\0') && text.len() <= 65536,
            "Invalid note"
        );
        let mapped = point.and_then(|p| self.layout.to_desktop(p));
        let at = mapped
            .or_else(|| {
                let [w, h] = self.layout.size.map(|v| v as f32);
                self.layout.to_desktop([w / 2., h / 2.])
            })
            .context("Missing screen")?;
        let size = size.map(|v| v * self.layout.scale());
        ensure!(size.is_none_or(|v| v.is_finite() && v > 0.), "Invalid size");
        Ok(Note {
            id: self.serial + 1,
            text: text.into(),
            at,
            placed: mapped.is_some(),
            label,
            size,
            colour,
            backing: backing(colour),
            painted: false,
            runs: math::split(text),
            measured: None,
        })
    }

    fn hit_notes(&self, path: &[[f32; 2]], radius: f32) -> Vec<u64> {
        let [dx, dy, dw, dh] = self.layout.screen.desktop.map(|v| v as f32);
        let [pw, ph] = self.layout.size.map(|v| v as f32);
        self.notes
            .iter()
            .filter(|n| {
                let [x, y, w, h] = n.measured.unwrap_or([n.at[0], n.at[1], 0., 0.]);
                let bounds = [
                    (x - dx) * pw / dw,
                    (y - dy) * ph / dh,
                    w * pw / dw,
                    h * ph / dh,
                ];
                place::hit(bounds, path, radius)
            })
            .map(|n| n.id)
            .collect()
    }

    fn insert_note(&mut self, mut n: Note, free_text: bool) {
        self.serial = n.id;
        if free_text {
            // "Make it bigger" often draws the same words again a little lower, and an answer can
            // grow word by word. Both change the note that is there.
            let same_words = |old: &str| {
                let (old, new) = (old.trim(), n.text.trim());
                !n.label && new.starts_with(old)
            };
            if let Some(old) = self.notes.iter().rev().find(|old| {
                old.label == n.label
                    && ((old.at[0] - n.at[0]).hypot(old.at[1] - n.at[1]) <= 8.
                        || same_words(&old.text))
                    && !self.shapes.iter().any(|s| s.note == Some(old.id))
            }) {
                n.id = old.id;
                n.measured = old.measured;
                if old.painted {
                    (n.backing, n.painted) = (old.backing, true)
                }
            }
            if let Some(paint) = self.paint.filter(|_| !n.label) {
                (n.backing, n.painted) = (paint, true)
            }
            if !n.label {
                if let Some(id) = self.replace.take() {
                    self.notes.retain(|old| old.id != id)
                }
                self.replies = match self.replies {
                    Replies::Empty => Replies::One(n.id),
                    Replies::One(id) if id == n.id => Replies::One(id),
                    _ => Replies::Many,
                };
            }
            self.notes.retain(|old| old.id != n.id);
        }
        self.notes.push(n);
    }

    pub fn draw(&mut self, draw: &Draw) -> Result<Changes> {
        let clear = matches!(draw, Draw::Clear);
        let mut cursor = None;
        let mut annotation = None;
        let mut note = None;
        let mut pen = None;
        let mut erased = vec![];
        // Resolve everything before replacing a visible answer or tool origin.
        match draw {
            Draw::Clear => {}
            Draw::Backing { colour, ahead } => {
                self.paint = None;
                if let Some([r, g, b, a]) = *colour {
                    // Names come slightly see-through, which is meant for lines, not for a card.
                    let paint = [r, g, b, if a >= 0.9 { 1. } else { a }];
                    self.paint = Some(paint);
                    if !ahead && let Some(n) = self.notes.iter_mut().rev().find(|n| !n.label) {
                        (n.backing, n.painted) = (paint, true)
                    }
                }
                return Ok(Changes {
                    notes: true,
                    damage: None,
                });
            }
            Draw::Text {
                text,
                at,
                label,
                size,
                colour,
            } => {
                let point = at.map(|s| resolve(s, self.origins[8])).transpose()?;
                note = Some(self.note(text, point, *label, *size, colour.unwrap_or(WHITE))?);
                cursor = point.map(|p| (8, p));
            }
            Draw::Stroke { points, size, .. } | Draw::Erase { points, size } => {
                let (slot, colour) = if let Draw::Stroke { pen, colour, .. } = draw {
                    ensure!((1..=7).contains(pen), "Invalid pen");
                    (*pen as usize, colour.unwrap_or([0.25, 0.75, 1., 0.95]))
                } else {
                    (0, WHITE)
                };
                let width = size.unwrap_or(5.);
                ensure!(
                    width > 0. && width <= 2. * self.layout.size[0].max(self.layout.size[1]) as f32,
                    "Invalid width"
                );
                let mut last = self.origins[slot];
                let mut path = Vec::with_capacity(points.len());
                for &spot in points {
                    let p = resolve(spot, last)?;
                    path.push(p);
                    last = Some(p);
                }
                pen = Some(Mark::line(&path, width, colour, slot == 0)?);
                cursor = last.map(|p| (slot, p));
                if slot == 0 {
                    erased = self.hit_notes(&path, width / 2.);
                }
            }
            Draw::Shape {
                id,
                shape,
                colour,
                width,
                label,
            } => {
                let colour = colour.unwrap_or([0.15, 0.88, 0.95, 0.92]);
                let mark = if let Shape::Text { at, text, size } = shape {
                    note = Some(self.note(text, Some(*at), true, Some(*size), colour)?);
                    None
                } else {
                    if let Some(text) = label {
                        let at = match *shape {
                            Shape::Box([x, y, w, h])
                            | Shape::Filled([x, y, w, h])
                            | Shape::Platter([x, y, w, h]) => Some([x.min(x + w), y.min(y + h)]),
                            Shape::Line(ref points) => points.first().copied(),
                            Shape::Circle { centre, .. } | Shape::Arc { centre, .. } => {
                                Some(centre)
                            }
                            Shape::Text { .. } => None,
                        };
                        note = Some(self.note(text, at, true, Some(20.), colour)?);
                    }
                    Some(Mark::shape(shape, width.clamp(2., 512.), colour)?)
                };
                annotation = Some(Annotation {
                    id: id.clone(),
                    mark,
                    note: note.as_ref().map(|n| n.id),
                });
            }
        }

        let previous = self.notes.len();
        if clear {
            self.origins.fill(None);
            self.replies = Replies::Empty;
            self.replace = None;
            self.shapes.clear();
            self.notes.clear();
        }
        if let Some((slot, p)) = cursor {
            self.origins[slot] = Some(p)
        }
        let added = annotation.is_some();
        let mut removed = None;
        if let Some(new) = annotation {
            let index = new
                .id
                .as_ref()
                .and_then(|id| self.shapes.iter().position(|s| s.id.as_ref() == Some(id)))
                .or_else(|| (self.shapes.len() >= 200).then_some(0));
            if let Some(i) = index {
                let old = self.shapes.remove(i);
                erased.extend(old.note);
                removed = old.mark;
            }
            self.shapes.push(new);
        }
        self.notes.retain(|n| !erased.contains(&n.id));
        let changed = note.is_some() || previous != self.notes.len();
        if let Some(n) = note {
            self.insert_note(n, matches!(draw, Draw::Text { .. }));
        }
        let mut dirty = vec![];
        if added {
            dirty.extend(removed.as_ref());
            dirty.extend(self.shapes.last().and_then(|s| s.mark.as_ref()));
        }
        let damage = self
            .surface
            .as_mut()
            .and_then(|s| s.update(clear, pen.as_ref(), &dirty, &self.shapes))
            .map(|r| [r.x() as u32, r.y() as u32, r.width(), r.height()]);
        Ok(Changes {
            notes: changed,
            damage,
        })
    }
}

#[cfg(test)]
mod tests;
