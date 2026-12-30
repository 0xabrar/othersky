use crate::{
    panel::Palette,
    settings::{Settings, Speed},
    *,
};
use rune::{LineCap, Shape, canvas, row};
use std::sync::LazyLock;
pub const SPEEDS: [&str; 3] = ["Easy to follow", "Balanced", "Fastest"];
pub const THINK: [&str; 4] = ["Off", "Low", "Medium", "High"];
pub const NAMES: [&str; 9] = [
    "Settings",
    "Start and stop",
    "Microphone",
    "What it sees",
    "Replies",
    "Mouse speed",
    "Thinking",
    "Personal",
    "Account",
];
const STOPS: [[u32; 4]; 6] = [
    [0xf4c4bb, 0x8a93d8, 0x4c62b6, 0x3a4f9f],
    [0xb9deff, 0x5fa5f0, 0x2468c4, 0x1a55ab],
    [0x83bbff, 0x3d84e8, 0x1c55bb, 0x14429a],
    [0xffdb97, 0xe59b42, 0xa55c12, 0x8a4806],
    [0xffb690, 0xd56a92, 0xa0417f, 0x83316f],
    [0x746ec2, 0x3b3c90, 0x191f56, 0x191f56],
];
pub fn tile(i: usize, p: &Settings, t: f32, voice: f32, microphone: &str) -> El {
    let [a, b, d, e] = STOPS[i].map(c);
    let mid = [0.34, 0.32, 0.36, 0.32, 0.34, 0.4][i];
    let value = match i {
        0 if p.toggle_shortcut.is_empty() => {
            if p.voice_start {
                format!("“{}”", p.start_phrase)
            } else {
                "Not set".into()
            }
        }
        0 => p.toggle_shortcut.replace('+', " + "),
        1 => microphone.to_string(),
        2 => "One screen".into(),
        3 => format!(
            "{}{}",
            match p.reply_size {
                17 => "Small",
                24 => "Large",
                _ => "Medium",
            },
            if p.read_aloud {
                ", read aloud"
            } else {
                " text"
            }
        ),
        4 => SPEEDS[p.mouse_speed as usize].into(),
        _ => THINK[p.thinking as usize].into(),
    };
    let white = Color::WHITE;
    let pic = match i {
        0 => {
            let mut r = row().gap(4.);
            let many = p.toggle_shortcut.matches('+').count() > 2;
            for key in p.toggle_shortcut.split('+') {
                r = r.child(
                    el().px(if many { 4. } else { 8. })
                        .h(26.)
                        .radius(7.)
                        .center()
                        .fill(white)
                        .shadow(2., 0., c(0x26345c).alpha(0.2))
                        .shadow(4., 8., c(0x26345c).alpha(0.17))
                        .child(label(
                            if key.is_empty() { "–" } else { key },
                            if many { 10. } else { 12.5 },
                            600.,
                            c(0x26345c),
                        )),
                )
            }
            r
        }
        1 => wave(21, t, white, voice),
        2 => monitor(84., 52., c(0x174a9f), white, c(0xc9dcf8)),
        3 => el()
            .radius(9.)
            .px(10.)
            .py(4.)
            .fill(c(0x121b2c))
            .shadow(4., 10., Color::BLACK.alpha(0.2))
            .child(label("Hello", p.reply_size as f32 - 3., 500., white)),
        4 => trail(p.mouse_speed, white),
        _ => sun(p.thinking as usize, white, true),
    };
    el().size(189., 134.)
        .radius(14.)
        .linear_gradient(
            std::f32::consts::PI,
            [
                (0., a),
                (mid, b),
                (if i == 5 { 0.8 } else { mid + 0.32 }, d),
                (1., e),
            ],
        )
        .child(el().size(189., 80.).center().child(pic))
        .child(label(NAMES[i + 1], 15., 600., white).absolute(14., 83.))
        .child(
            label(value, 14., 400., white.alpha(0.90))
                .absolute(14., 104.)
                .w(161.)
                .truncate(),
        )
}
/// Bars that follow the voice. `t` keeps them from standing still in a long sound.
fn wave(n: usize, t: f32, color: Color, voice: f32) -> El {
    let small = n == 21;
    let [gap, width, tall] = if small {
        [3., 3.5, 46.]
    } else {
        [4., 5., 104.]
    };
    let half = (n - 1) as f32 / 2.;
    row().center_y().gap(gap).children((0..n).map(|i| {
        let i = i as f32;
        let hill = 1. - (i - half).abs() / (n as f32 / 2. + 2.5);
        let ripple = 0.3 + 0.7 * (i * 1.9 + t * 5.).sin().abs();
        let part = 0.05 + 0.93 * voice * hill * ripple;
        el().size(width, part * tall).radius(width / 2.).fill(color)
    }))
}
fn monitor(w: f32, h: f32, edge: Color, bg: Color, block: Color) -> El {
    let mut frame = el()
        .size(w, h)
        .radius(if w < 100. { 9. } else { 10. })
        .fill(bg)
        .border(4., edge)
        .shadow(6., 15., Color::BLACK.alpha(0.15));
    for (x, y, r, b) in [
        (0.07, 0.1, 0.44, 0.8),
        (0.57, 0.1, 0.36, 0.36),
        (0.57, 0.56, 0.36, 0.34),
    ] {
        frame = frame.child(
            el().absolute(4. + x * (w - 8.), 4. + y * (h - 8.))
                .size(r * (w - 8.), b * (h - 8.))
                .radius(3.)
                .fill(block),
        )
    }
    frame
}
/// Half circles that light up one by one, from the middle out.
fn sun(choice: usize, color: Color, small: bool) -> El {
    let ([w, h], rings, [lit, dim, off]) = if small {
        ([160., 80.], [55., 41.8, 28.5, 16.1], [0.24, 0.08, 0.4])
    } else {
        ([270., 168.], [118., 92., 66., 40.], [0.17, 0.045, 0.35])
    };
    let mut root = el().size(w, h).clip_rounded(0.);
    for (i, r) in rings.into_iter().enumerate() {
        let shown = match (i, choice) {
            (3, 0) => off,
            (3, _) => 1.,
            _ if choice >= 3 - i => lit,
            _ => dim,
        };
        root = root.child(
            el().key(format!("ring{i}"))
                .size(2. * r, 2. * r)
                .radius(r)
                .absolute(w / 2. - r, h - r)
                .fill(color)
                .animated_changes()
                .opacity(shown)
                .opacity_motion(motion::RING),
        )
    }
    root
}

/// A path the mouse takes, cut into short straight pieces so it can be measured.
struct Route {
    points: Vec<[f32; 2]>,
    /// How far along the route each point is.
    far: Vec<f32>,
}
impl Route {
    fn new(curves: &[[[f32; 2]; 4]]) -> Self {
        const PIECES: usize = 48;
        let mut points = vec![curves[0][0]];
        for curve in curves {
            points.extend((1..=PIECES).map(|i| bezier(*curve, i as f32 / PIECES as f32)));
        }
        let mut far = vec![0.];
        for pair in points.windows(2) {
            let step = (pair[1][0] - pair[0][0]).hypot(pair[1][1] - pair[0][1]);
            far.push(far[far.len() - 1] + step);
        }
        Self { points, far }
    }
    fn length(&self) -> f32 {
        self.far[self.far.len() - 1]
    }
    fn at(&self, distance: f32) -> [f32; 2] {
        let i = self.far.partition_point(|f| *f < distance);
        if i == 0 || i == self.far.len() {
            return self.points[i.min(self.points.len() - 1)];
        }
        let part = (distance - self.far[i - 1]) / (self.far[i] - self.far[i - 1]).max(1e-6);
        [0, 1].map(|n| {
            let [a, b] = [self.points[i - 1][n], self.points[i][n]];
            a + (b - a) * part
        })
    }
    /// The route from one distance to another.
    fn part(&self, from: f32, to: f32) -> Vec<[f32; 2]> {
        let inner = self.points.iter().zip(&self.far);
        let inner = inner.filter(|(_, far)| **far > from && **far < to);
        std::iter::once(self.at(from))
            .chain(inner.map(|(point, _)| *point))
            .chain(std::iter::once(self.at(to)))
            .collect()
    }
    /// Dashes `on` long with `gap` between them. Round ends make a very short one a dot.
    fn dashes(&self, on: f32, gap: f32, width: f32, color: Color) -> Shape {
        let count = (self.length() / (on + gap)) as usize + 1;
        (0..count).fold(Shape::new(), |shape, i| {
            let from = i as f32 * (on + gap);
            let to = (from + on).min(self.length());
            shape.stroke(self.part(from, to), width, color)
        })
    }
}
fn bezier(p: [[f32; 2]; 4], t: f32) -> [f32; 2] {
    let a = 1. - t;
    [0, 1].map(|i| {
        a.powi(3) * p[0][i]
            + 3. * a * a * t * p[1][i]
            + 3. * a * t * t * p[2][i]
            + t.powi(3) * p[3][i]
    })
}
const DOT: f32 = 0.01;
static LONG_WAY: LazyLock<Route> = LazyLock::new(|| {
    Route::new(&[
        [[44., 122.], [110., 150.], [150., 26.], [214., 62.]],
        [[214., 62.], [278., 98.], [292., 128.], [338., 52.]],
    ])
});
static SHORT_WAY: LazyLock<Route> =
    LazyLock::new(|| Route::new(&[[[10., 39.], [40., 43.], [40., 13.], [82., 14.5]]]));

/// The mouse on its way, at the speed it will have. It waits at the end, then sets off again.
fn journey(speed: Speed, time: f32, color: Color, edge: Color) -> El {
    const REST: f32 = 1.6;
    let takes = [2.1, 0.85, 0.1][speed as usize];
    let gone = ease((time % (takes + REST)) / takes) * LONG_WAY.length();
    let [x, y] = LONG_WAY.at(gone);
    let route = LONG_WAY
        .dashes(DOT, 10. - DOT, 3., color.alpha(0.25))
        .stroke(LONG_WAY.part(0., gone), 3., color);
    el().size(388., 168.)
        .child(
            el().size(18., 18.)
                .radius(9.)
                .absolute(329., 43.)
                .border(2.5, color),
        )
        .child(canvas(route).size(388., 168.).absolute(0., 0.))
        .child(mouse(color, edge, [x, y]))
}
/// The mouse with its tip on this point.
fn mouse(ink: Color, edge: Color, tip: [f32; 2]) -> El {
    const SIZE: f32 = 36.;
    let [x, y] = tip.map(|v| v - pointer::tip(SIZE));
    pointer::shape(SIZE, ink, edge).absolute(x, y)
}
/// The same path, small, drawn the way the chosen speed feels.
fn trail(speed: Speed, color: Color) -> El {
    let part = SHORT_WAY.length() / 100.;
    let path = match speed {
        Speed::Easy => SHORT_WAY.dashes(DOT, 10. * part - DOT, 3., color),
        Speed::Balanced => SHORT_WAY.dashes(9. * part, 9.2 * part, 3., color),
        Speed::Fastest => Shape::new().stroke(SHORT_WAY.part(0., SHORT_WAY.length()), 3., color),
    };
    let arrow = vec![[90., 13.], [111., 25.5], [101.5, 27.5], [97., 36.5]];
    let shape =
        path.fill(arrow.clone(), color)
            .stroke_with(arrow, true, 1.5, LineCap::Round, color);
    canvas(shape.view_box(118., 50.)).size(127.4, 54.)
}

pub fn hero(i: usize, p: &Settings, t: f32, pal: Palette, voice: f32) -> El {
    let (bg, ink) = pal.tint(i);
    let pic = match i {
        1 => wave(33, t, ink, voice),
        2 => rune::col()
            .center()
            .gap(9.)
            .child(monitor(150., 84., ink, pal.card, ink.alpha(0.16)))
            .child(label("Built-in screen", 14., 550., ink)),
        3 => {
            let mut paper = el()
                .absolute(34., 26.)
                .size(320., 160.)
                .radius(12.)
                .fill(pal.card)
                .border(1., ink.alpha(0.14))
                .shadow(8., 22., Color::BLACK.alpha(0.15));
            for (y, w) in [(20., 134.), (38., 210.), (112., 166.)] {
                paper = paper.child(
                    el().size(w, 7.)
                        .radius(4.)
                        .fill(ink.alpha(0.14))
                        .absolute(18., y),
                )
            }
            el().size(388., 168.).center().child(paper).child(
                el().mt(20.)
                    .px(15.)
                    .py(10.)
                    .radius(14.)
                    .fill(c(0x121b2c))
                    .shadow(6., 18., Color::BLACK.alpha(0.2))
                    .child(label(
                        "Yes, I can hear you",
                        p.reply_size as f32,
                        480.,
                        Color::WHITE,
                    )),
            )
        }
        4 => journey(p.mouse_speed, t, ink, pal.card),
        _ => sun(p.thinking as usize, ink, false),
    };
    el().size(388., 168.)
        .center()
        .radius(14.)
        .clip_rounded(14.)
        .fill(bg)
        .border(1., ink.alpha(0.09))
        .child(pic)
}
fn ease(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    if t < 0.5 {
        4. * t * t * t
    } else {
        1. - 4. * (1. - t).powi(3)
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mouse_keeps_to_its_path_and_ends_in_the_circle() {
        assert_eq!(LONG_WAY.at(0.), [44., 122.]);
        assert_eq!(LONG_WAY.at(LONG_WAY.length()), [338., 52.]);
        let step = LONG_WAY.length() / 200.;
        for i in 0..200 {
            let [a, b] = [i, i + 1].map(|n| LONG_WAY.at(n as f32 * step));
            let moved = (a[0] - b[0]).hypot(a[1] - b[1]);
            assert!((moved - step).abs() < 0.05, "uneven at {i}: {moved}");
        }
    }

    #[test]
    fn the_drawn_part_ends_at_the_mouse() {
        for gone in [0., 7., 160., LONG_WAY.length()] {
            assert_eq!(LONG_WAY.part(0., gone).last(), Some(&LONG_WAY.at(gone)));
        }
    }
}
