use othersky_core::Rgba;
use ratex_font::FontId;
use ratex_types::{display_item::DisplayItem, math_style::MathStyle, path_command::PathCommand};
use tiny_skia::*;
use ttf_parser::{Face, OutlineBuilder};

pub enum Run {
    Text(String),
    Math(Formula),
}

pub struct Formula {
    pub display: bool,
    pub source: String,
    paths: Vec<Path>,
    bounds: Rect,
    baseline: f32,
}

pub struct Picture {
    pub width: u32,
    pub height: u32,
    /// Distance down from the top edge to the surrounding text baseline.
    pub baseline: f32,
    pub pixels: Vec<u8>,
}

pub(crate) fn split(text: &str) -> Vec<Run> {
    let mut runs = vec![];
    let mut attempts = 0;
    let mut plain = 0;
    let mut pos = 0;
    let mut exhausted = vec![];
    while attempts < 64
        && let Some(offset) = text[pos..].find(['$', '\\', '`'])
    {
        let start = pos + offset;
        let rest = &text[start..];
        if rest.starts_with('`') {
            let count = rest.len() - rest.trim_start_matches('`').len();
            pos = start + count;
            if let Some(end) = text[pos..].find(&rest[..count]) {
                pos += end + count
            }
            continue;
        }
        let Some((open, close, display)) = [
            (r"\(", r"\)", false),
            (r"\[", r"\]", true),
            ("$$", "$$", true),
            ("$", "$", false),
        ]
        .into_iter()
        .find(|(open, _, _)| rest.starts_with(open)) else {
            pos = start + 1 + rest[1..].chars().next().map_or(0, char::len_utf8);
            continue;
        };
        pos = start + open.len();
        if exhausted.contains(&close) {
            continue;
        }
        let mut escaped = false;
        let end = text[pos..].char_indices().find_map(|(i, c)| {
            if std::mem::take(&mut escaped) {
                return None;
            }
            escaped = c == '\\';
            (text[pos + i..].starts_with(close)).then_some(pos + i)
        });
        let Some(end) = end else {
            exhausted.push(close);
            continue;
        };
        let source = &text[pos..end];
        let after = end + close.len();
        if source.trim().is_empty() {
            continue;
        }
        if open == "$" {
            // A currency amount, environment variable or template can be
            // followed by a second dollar that starts another value.
            let word = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '$');
            if source.trim() != source
                || source.contains('\n')
                || text[..start].ends_with(word)
                || text[after..].starts_with(|c| word(c) || matches!(c, '{' | '('))
            {
                continue;
            }
        }
        attempts += 1;
        pos = after;
        if let Some(formula) = Formula::parse(source, display) {
            if start > plain {
                runs.push(Run::Text(text[plain..start].into()))
            }
            runs.push(Run::Math(formula));
            plain = after;
        }
    }
    if plain < text.len() {
        runs.push(Run::Text(text[plain..].into()))
    }
    runs
}

impl Formula {
    fn parse(source: &str, display: bool) -> Option<Self> {
        if source.len() > 2048 {
            return None;
        }
        let nodes = ratex_parser::parse(source.trim()).ok()?;
        let style = if display {
            MathStyle::Display
        } else {
            MathStyle::Text
        };
        let layout = ratex_layout::layout(
            &nodes,
            &ratex_layout::LayoutOptions {
                style,
                ..Default::default()
            },
        );
        ratex_layout::validate_layout(&layout).ok()?;
        let list = ratex_layout::to_display_list(&layout);
        if ![list.width, list.height, list.depth]
            .iter()
            .all(|v| v.abs() <= 400.)
            || list.width <= 0.
        {
            return None;
        }
        let mut bounds = Rect::from_xywh(0., 0., list.width as f32, list.total_height() as f32)?;
        let limit = bounds.outset(0.5, 0.5)?;
        let mut paths = Vec::new();
        for item in list.items {
            let path = match item {
                DisplayItem::GlyphPath {
                    x,
                    y,
                    scale,
                    font,
                    char_code,
                    ..
                } => {
                    let id = FontId::parse(&font)?;
                    let ch = ratex_font::katex_ttf_glyph_char(id, char_code);
                    if ch.is_whitespace() {
                        continue;
                    }
                    let bytes =
                        ratex_katex_fonts::ttf_bytes(&format!("KaTeX_{}.ttf", id.as_str()))?;
                    let face = Face::parse(&bytes, 0).ok()?;
                    let mut glyph = Glyph(PathBuilder::new());
                    face.outline_glyph(face.glyph_index(ch)?, &mut glyph)?;
                    let factor = scale as f32 / face.units_per_em() as f32;
                    glyph.0.finish()?.transform(Transform::from_row(
                        factor, 0., 0., -factor, x as f32, y as f32,
                    ))?
                }
                DisplayItem::Line {
                    x,
                    y,
                    width,
                    thickness,
                    ..
                } => {
                    let t = thickness.max(0.05);
                    PathBuilder::from_rect(Rect::from_xywh(
                        x as f32,
                        (y - t / 2.) as f32,
                        width as f32,
                        t as f32,
                    )?)
                }
                DisplayItem::Rect {
                    x,
                    y,
                    width,
                    height,
                    ..
                } => {
                    if width.min(height) >= 0.2 {
                        continue;
                    }
                    PathBuilder::from_rect(Rect::from_xywh(
                        x as f32,
                        y as f32,
                        width as f32,
                        height as f32,
                    )?)
                }
                DisplayItem::Path {
                    x,
                    y,
                    commands,
                    fill,
                    ..
                } => {
                    let mut p = PathBuilder::new();
                    for cmd in commands {
                        match cmd {
                            PathCommand::MoveTo { x, y } => p.move_to(x as f32, y as f32),
                            PathCommand::LineTo { x, y } => p.line_to(x as f32, y as f32),
                            PathCommand::QuadTo { x1, y1, x, y } => {
                                p.quad_to(x1 as f32, y1 as f32, x as f32, y as f32)
                            }
                            PathCommand::CubicTo {
                                x1,
                                y1,
                                x2,
                                y2,
                                x,
                                y,
                            } => p.cubic_to(
                                x1 as f32, y1 as f32, x2 as f32, y2 as f32, x as f32, y as f32,
                            ),
                            PathCommand::Close => p.close(),
                        }
                    }
                    let path = p
                        .finish()?
                        .transform(Transform::from_translate(x as f32, y as f32))?;
                    if fill {
                        path
                    } else {
                        path.stroke(
                            &Stroke {
                                width: 0.05,
                                ..Default::default()
                            },
                            64.,
                        )?
                    }
                }
            };
            bounds = bounds.join(&path.bounds())?;
            if limit.intersect(&bounds) != Some(bounds) {
                return None;
            }
            paths.push(path);
        }
        if paths.is_empty() {
            return None;
        }
        Some(Self {
            display,
            source: source.into(),
            paths,
            bounds,
            baseline: list.height as f32,
        })
    }

    /// Render after the app has chosen a font size, including local defaults.
    pub fn render(&self, size: f32, [r, g, b, a]: Rgba) -> Option<Picture> {
        let scale = size * 1.2;
        let width = (self.bounds.width() * scale).ceil() as u32;
        let height = (self.bounds.height() * scale).ceil() as u32;
        if width.checked_mul(height)? > 16_777_216 {
            return None;
        }
        let mut image = Pixmap::new(width, height)?;
        let mut paint = Paint::default();
        paint.set_color(Color::from_rgba(r, g, b, a)?);
        let transform = Transform::from_scale(scale, scale)
            .pre_translate(-self.bounds.left(), -self.bounds.top());
        for p in &self.paths {
            image.fill_path(p, &paint, FillRule::Winding, transform, None)
        }
        let mut pixels = vec![0; image.data().len()];
        crate::raster::straight(image.pixels(), &mut pixels);
        Some(Picture {
            width,
            height,
            pixels,
            baseline: (self.baseline - self.bounds.top()) * scale,
        })
    }
}

struct Glyph(PathBuilder);
impl OutlineBuilder for Glyph {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to(x, y)
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to(x, y)
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.0.quad_to(x1, y1, x, y)
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.0.cubic_to(x1, y1, x2, y2, x, y)
    }
    fn close(&mut self) {
        self.0.close()
    }
}
