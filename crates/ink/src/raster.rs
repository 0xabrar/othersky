use anyhow::{Context, Result, ensure};
use othersky_core::{Layout, Rgba, Shape};
use tiny_skia::*;

pub struct Raster<'a> {
    pub width: u32,
    pub height: u32,
    /// Straight RGBA, four bytes per pixel, no row padding.
    pub pixels: &'a [u8],
}

pub(crate) fn straight(src: &[PremultipliedColorU8], dst: &mut [u8]) {
    for (p, out) in src.iter().zip(dst.as_chunks_mut::<4>().0) {
        if p.alpha() == 0 {
            out.fill(0);
            continue;
        }
        let c = p.demultiply();
        out.copy_from_slice(&[c.red(), c.green(), c.blue(), c.alpha()]);
    }
}

pub(crate) struct Mark {
    path: Path,
    width: f32,
    fill: Option<f32>,
    colour: Rgba,
    erase: bool,
}

impl Mark {
    pub fn line(points: &[[f32; 2]], width: f32, colour: Rgba, erase: bool) -> Result<Self> {
        let &[x, y] = points.first().context("Missing point")?;
        let mut path = PathBuilder::new();
        path.move_to(x, y);
        for &[a, b] in &points[1..] {
            path.line_to(a, b)
        }
        if points.iter().all(|p| *p == [x, y]) {
            // Skia omits a zero-length path even with round caps.
            return Ok(Self {
                path: PathBuilder::from_circle(x, y, width / 2.).context("Invalid dot")?,
                width: 0.,
                fill: Some(colour[3]),
                colour,
                erase,
            });
        }
        Ok(Self {
            path: path.finish().context("Invalid path")?,
            width,
            colour,
            fill: None,
            erase,
        })
    }

    pub fn shape(shape: &Shape, width: f32, colour: Rgba) -> Result<Self> {
        let mut fill = None;
        let path = match *shape {
            Shape::Box([x, y, w, h])
            | Shape::Filled([x, y, w, h])
            | Shape::Platter([x, y, w, h]) => {
                fill = match shape {
                    Shape::Filled(_) => Some(0.25),
                    Shape::Platter(_) => Some(0.72),
                    _ => None,
                };
                let rect = Rect::from_xywh(x.min(x + w), y.min(y + h), w.abs(), h.abs())
                    .context("Invalid box")?;
                PathBuilder::from_rect(rect)
            }
            Shape::Circle {
                centre: [x, y],
                radius,
            } => PathBuilder::from_circle(x, y, radius).context("Invalid circle")?,
            Shape::Arc {
                centre: [x, y],
                radius,
                from,
                to,
            } => {
                ensure!(
                    radius > 0. && radius <= 1e6 && from.abs() <= 720. && to.abs() <= 720.,
                    "Invalid arc"
                );
                let sweep = (to - from).to_radians();
                let steps = (sweep.abs() * radius.sqrt()).ceil().max(1.) as usize;
                let points: Vec<_> = (0..=steps)
                    .map(|i| {
                        let a = from.to_radians() + sweep * i as f32 / steps as f32;
                        [x + radius * a.cos(), y + radius * a.sin()]
                    })
                    .collect();
                return Self::line(&points, width, colour, false);
            }
            Shape::Line(ref points) => return Self::line(points, width, colour, false),
            Shape::Text { .. } => anyhow::bail!("Expected geometry"),
        };
        Ok(Self {
            path,
            width,
            fill,
            colour,
            erase: false,
        })
    }

    fn bounds(&self) -> Option<Rect> {
        let pad = self.width / 2.;
        self.path.bounds().outset(pad, pad)
    }

    fn paint(&self, pixmap: &mut Pixmap, transform: Transform) {
        let [r, g, b, a] = self.colour;
        let mut paint = Paint::default();
        if self.erase {
            paint.blend_mode = BlendMode::Clear
        }
        if let Some(alpha) = self.fill {
            paint.set_color(Color::from_rgba(r, g, b, alpha).unwrap_or(Color::TRANSPARENT));
            pixmap.fill_path(&self.path, &paint, FillRule::Winding, transform, None);
        }
        if self.width > 0. {
            paint.set_color(Color::from_rgba(r, g, b, a).unwrap_or(Color::TRANSPARENT));
            let stroke = Stroke {
                width: self.width,
                line_cap: LineCap::Round,
                line_join: LineJoin::Round,
                ..Default::default()
            };
            pixmap.stroke_path(&self.path, &paint, &stroke, transform, None);
        }
    }
}

pub(crate) struct Surface {
    transform: Transform,
    pens: Pixmap,
    rgba: Vec<u8>,
    occupied: Option<Rect>,
}

impl Surface {
    pub fn new(layout: &Layout) -> Option<Self> {
        let [w, h] = layout.size.map(|n| n as f32);
        let [_, _, width, height] = layout.screen.desktop;
        if width <= 0 || height <= 0 || w == 0. || h == 0. {
            return None;
        }
        let transform = Transform::from_scale(width as f32 / w, height as f32 / h);
        let pens = Pixmap::new(width as u32, height as u32)?;
        Some(Self {
            transform,
            rgba: vec![0; pens.data().len()],
            pens,
            occupied: None,
        })
    }
    pub fn raster(&self) -> Raster<'_> {
        Raster {
            width: self.pens.width(),
            height: self.pens.height(),
            pixels: &self.rgba,
        }
    }
    fn region(&self, mark: &Mark) -> Option<Rect> {
        mark.bounds()?
            .transform(self.transform)?
            .outset(1., 1.)?
            .intersect(&IntRect::from_xywh(0, 0, self.pens.width(), self.pens.height())?.to_rect())
    }
    pub fn update(
        &mut self,
        clear: bool,
        pen: Option<&Mark>,
        dirty: &[&Mark],
        shapes: &[crate::Annotation],
    ) -> Option<IntRect> {
        let mut area = None;
        if clear && let Some(old) = self.occupied.take() {
            area = Some(old);
        }
        for mark in dirty.iter().copied().chain(pen) {
            if let Some(region) = self.region(mark) {
                area = Some(area.and_then(|a| a.join(&region)).unwrap_or(region));
                self.occupied = Some(
                    self.occupied
                        .and_then(|a| a.join(&region))
                        .unwrap_or(region),
                );
            }
        }
        let rect = area?.round_out()?;
        if let Some(mark) = pen {
            mark.paint(&mut self.pens, self.transform)
        }
        // Erasing affects pens only. Recompose intersecting annotations over
        // the affected rows, without cloning a screen for each pointer sample.
        let mut patch = None;
        for mark in shapes.iter().filter_map(|s| s.mark.as_ref()) {
            if self
                .region(mark)
                .and_then(|r| r.intersect(&rect.to_rect()))
                .is_none()
            {
                continue;
            }
            if patch.is_none() {
                patch = Some(self.pens.clone_rect(rect)?);
            }
            let target = patch.as_mut()?;
            mark.paint(
                target,
                self.transform
                    .post_translate(-rect.x() as f32, -rect.y() as f32),
            );
        }
        let width = rect.width() as usize;
        for row in 0..rect.height() as usize {
            let start = (rect.y() as usize + row) * self.pens.width() as usize + rect.x() as usize;
            if clear {
                self.pens.pixels_mut()[start..start + width]
                    .fill(PremultipliedColorU8::TRANSPARENT);
                self.rgba[start * 4..(start + width) * 4].fill(0);
                continue;
            }
            let src = match &patch {
                Some(p) => &p.pixels()[row * width..(row + 1) * width],
                _ => &self.pens.pixels()[start..start + width],
            };
            straight(src, &mut self.rgba[start * 4..(start + width) * 4]);
        }
        Some(rect)
    }
}
