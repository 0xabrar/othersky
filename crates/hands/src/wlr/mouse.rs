//! Which virtual pointer there is, and what its coordinates mean.
use super::*;

fn bound(one_per_screen: bool, version: u32, count: usize) -> Result<bool> {
    ensure!(
        !one_per_screen || version >= 2 || count == 1,
        "Multiple Niri outputs need virtual pointer v2"
    );
    Ok(one_per_screen && version >= 2)
}

pub(super) fn absolute(
    monitors: &[Monitor],
    shared: &Monitor,
    bound: bool,
    [x, y]: [i32; 2],
) -> Result<[u32; 4]> {
    ensure!(shared.contains([x, y]), "Pointer outside shared screen");
    if !bound {
        let [mut l, mut t, _, _] = shared.rect;
        let (mut r, mut b) = (l, t);
        for output in monitors {
            let [a, c, w, h] = output.rect;
            l = l.min(a);
            t = t.min(c);
            r = r.max(a + w);
            b = b.max(c + h);
        }
        return Ok([
            (x - l) as u32,
            (y - t) as u32,
            (r - l) as u32,
            (b - t) as u32,
        ]);
    }
    // Smithay applies the output transform after normalizing the device axes.
    let [l, t, w, h] = shared.rect;
    let mut point = [(x - l) as u32, (y - t) as u32];
    let mut size = [w as u32, h as u32];
    for _ in 0..shared.transform % 4 {
        point = [point[1], size[0] - point[0]];
        size.swap(0, 1);
    }
    if shared.transform >= 4 {
        let axis = (shared.transform % 2) as usize;
        point[axis] = size[axis] - point[axis];
    }
    Ok([point[0], point[1], size[0], size[1]])
}

impl Wlr {
    pub(super) fn make_pointer(&mut self, shared: Option<u32>) -> Result<()> {
        if let Some(p) = self.pointer.take() {
            p.destroy()
        }
        let Some(manager) = &self.display.state.pointers else {
            return Ok(());
        };
        let seat = self.display.state.seat.as_ref();
        let q = &self.display.handle();
        self.bound = bound(
            self.quirks.mouse.one_per_screen,
            manager.version(),
            self.monitors.len(),
        )?;
        self.pointer = if !self.bound {
            Some(manager.create_virtual_pointer(seat, q, ()))
        } else if let Some(id) = shared {
            let output = self.display.output(id).context("Missing output")?;
            Some(manager.create_virtual_pointer_with_output(seat, Some(output), q, ()))
        } else {
            None
        };
        Ok(())
    }
    pub(super) fn shared(&self, layout: &Layout) -> Result<&Monitor> {
        self.monitors
            .iter()
            .find(|m| m.name == layout.screen.id && m.rect == layout.screen.desktop)
            .context("Screen layout changed")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn monitor(global: u32, rect: [i32; 4], transform: u32) -> Monitor {
        Monitor {
            global,
            name: global.to_string(),
            rect,
            mode: [2400, 1440],
            scale: 2,
            transform,
        }
    }
    #[test]
    fn virtual_pointer_versions() {
        assert!(!bound(false, 1, 2).unwrap());
        assert!(!bound(true, 1, 1).unwrap());
        assert!(bound(true, 1, 2).is_err());
        assert!(bound(true, 2, 2).unwrap());
    }
    #[test]
    fn unbound_uses_full_desktop_even_if_only_one_screen_shared() {
        let m = [
            monitor(1, [-1600, -960, 1600, 960], 0),
            monitor(2, [-500, 0, 1920, 1080], 0),
        ];
        assert_eq!(
            absolute(&m, &m[0], false, [-1600, -960]).unwrap(),
            [0, 0, 3020, 2040]
        );
        assert_eq!(
            absolute(&m, &m[1], false, [1419, 1079]).unwrap(),
            [3019, 2039, 3020, 2040]
        );
        for bound in [false, true] {
            assert!(absolute(&m, &m[1], bound, [-501, 0]).is_err());
            assert!(absolute(&m, &m[0], bound, [0, 0]).is_err());
        }
    }
    #[test]
    fn bound_axes_round_trip_through_all_transforms() {
        for t in 0..8 {
            let m = [monitor(4, [-1600, 40, 1600, 960], t)];
            for x in [0, 100, 799, 1599] {
                for y in [0, 119, 480, 959] {
                    let [a, b, w, h] = absolute(&m, &m[0], true, [x - 1600, y + 40]).unwrap();
                    assert!(a <= w && b <= h);
                    let p = match t {
                        0 => [a, b],
                        1 => [h - b, a],
                        2 => [w - a, h - b],
                        3 => [b, w - a],
                        4 => [w - a, b],
                        5 => [b, a],
                        6 => [a, h - b],
                        _ => [h - b, w - a],
                    };
                    assert_eq!(p, [x as u32, y as u32]);
                }
            }
        }
    }
}
