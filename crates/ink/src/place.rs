use crate::Note;

/// Desktop x, y, width and height.
pub type Bounds = [f32; 4];

/// The closest free position is either the requested position (clamped to the
/// screen) or flush with an obstacle on one or both axes.
pub fn place(note: &Note, size: [f32; 2], screen: Bounds, avoid: &[Bounds]) -> Bounds {
    let [left, top, sw, sh] = screen;
    let w = size[0].min(sw);
    let h = size[1].min(sh);
    let [x, y] = note.at;
    let mut obstacles = avoid.to_vec();
    if note.label {
        obstacles.push([x - 8., y - 8., 16., 16.]);
    }
    let px = x.clamp(left, left + (sw - w));
    let py = y.clamp(top, top + (sh - h));
    let mut xs = vec![px];
    let mut ys = vec![py];
    for &[l, t, width, height] in &obstacles {
        xs.extend([l - w, l + width]);
        ys.extend([t - h, t + height]);
    }
    let mut best = [px, py, w, h];
    let mut distance = f32::INFINITY;
    for a in xs {
        if a < left || a > left + (sw - w) {
            continue;
        }
        for &b in &ys {
            let d = (px - a).powi(2) + (py - b).powi(2);
            if b < top || b > top + (sh - h) || d >= distance {
                continue;
            }
            if obstacles
                .iter()
                .all(|&[l, t, r, s]| a + w <= l || b + h <= t || a >= l + r || b >= t + s)
            {
                best = [a, b, w, h];
                if d == 0. {
                    return best;
                }
                distance = d;
            }
        }
    }
    best
}

pub(crate) fn hit([x, y, w, h]: Bounds, points: &[[f32; 2]], radius: f32) -> bool {
    // A swept disk meets a rectangle along an edge or at a rounded corner.
    let inside = |[a, b]: [f32; 2]| (a - a.clamp(x, x + w)).hypot(b - b.clamp(y, y + h)) <= radius;
    if points.iter().copied().any(inside) {
        return true;
    }
    points.windows(2).any(|p| {
        let [a, b] = p[0];
        let dx = p[1][0] - a;
        let dy = p[1][1] - b;
        let len = dx * dx + dy * dy;
        if len == 0. {
            return false;
        }
        for l in [x, x + w] {
            let t = (l - a) / dx;
            if (0. ..=1.).contains(&t) && (y..=y + h).contains(&(b + t * dy)) {
                return true;
            }
            for k in [y, y + h] {
                let t = (((l - a) * dx + (k - b) * dy) / len).clamp(0., 1.);
                if (a + t * dx - l).hypot(b + t * dy - k) <= radius {
                    return true;
                }
            }
        }
        [y, y + h].iter().any(|k| {
            let t = (k - b) / dy;
            (0. ..=1.).contains(&t) && (x..=x + w).contains(&(a + t * dx))
        })
    })
}
