//! The way from one place to another, checked against the shared screen before anything moves.
use super::*;
use othersky_core::{Axis, Spot};

/// How the mouse is told to go.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Way {
    /// To a place.
    To,
    /// By a distance.
    By,
    /// By a distance that may go on past the edge of the whole desktop, which has this size.
    Past([f32; 2]),
}

pub(crate) struct Path {
    pub start: [f32; 2],
    pub end: [f32; 2],
    pub way: Way,
}

impl Path {
    pub fn new(start: [f32; 2], spot: Spot, layout: &Layout, drag: bool) -> Result<Self> {
        let relative = spot.iter().any(|a| matches!(a, Axis::By(_)));
        let mut point = layout.to_picture(start).unwrap_or([f32::NAN; 2]);
        if relative {
            ensure!(
                point.iter().all(|v| v.is_finite()),
                "Pointer outside shared screen"
            );
        }
        for (p, axis) in point.iter_mut().zip(spot) {
            *p = match axis {
                Axis::Stay => *p,
                Axis::At(v) => v,
                Axis::By(v) => *p + v,
            };
        }
        let end = layout
            .to_desktop(point)
            .ok_or_else(|| anyhow::anyhow!("Outside shared screen"))?
            .map(f32::round);
        let path = Self {
            start,
            end,
            way: if relative { Way::By } else { Way::To },
        };
        let inside = |t| layout.to_picture(path.at(t)).is_some();
        ensure!(inside(1.) && (!drag || inside(0.)), "Outside shared screen");
        Ok(path)
    }
    /// Checks the place where the edge will stop the mouse, and keeps the whole distance for the
    /// apps that listen to it.
    pub fn past(start: [f32; 2], spot: Spot, layout: &Layout, edges: [f32; 2]) -> Result<Self> {
        ensure!(
            layout.to_picture(start).is_some(),
            "Pointer outside shared screen"
        );
        let scale = layout.scale();
        let end = std::array::from_fn(|i| {
            start[i]
                + match spot[i] {
                    Axis::By(v) => (v * scale).round(),
                    _ => 0.,
                }
        });
        let path = Self {
            start,
            end,
            way: Way::Past(edges),
        };
        ensure!(
            layout.to_picture(within(edges, path.at(1.))).is_some(),
            "Outside shared screen"
        );
        Ok(path)
    }
    pub fn at(&self, t: f32) -> [f32; 2] {
        std::array::from_fn(|i| (self.start[i] + (self.end[i] - self.start[i]) * t).round())
    }
}

/// Where the mouse stops on a desktop of this size.
pub(crate) fn within(edges: [f32; 2], at: [f32; 2]) -> [f32; 2] {
    std::array::from_fn(|i| at[i].clamp(0., edges[i] - 1.))
}

#[cfg(test)]
mod tests {
    use super::*;
    use othersky_core::{Axis::*, Screen};

    #[test]
    fn a_jump_may_start_on_another_monitor_but_a_drag_may_not() -> Result<()> {
        let layout = Layout {
            epoch: 1,
            size: [100, 100],
            screen: Screen {
                id: String::new(),
                name: String::new(),
                desktop: [400, 0, 200, 200],
            },
        };
        let target = [At(20.), At(50.)];
        let elsewhere = [50., 100.];
        assert_eq!(
            Path::new(elsewhere, target, &layout, false)?.end,
            [440., 100.]
        );
        assert!(Path::new(elsewhere, target, &layout, true).is_err());
        assert!(Path::new(elsewhere, [By(80.), Stay], &layout, false).is_err());
        let start = [450., 100.];
        assert_eq!(Path::new(start, target, &layout, true)?.end, [440., 100.]);
        assert_eq!(
            Path::new(start, [By(10.), At(40.)], &layout, false)?.end,
            [470., 80.]
        );
        assert!(Path::new(start, [By(80.), Stay], &layout, false).is_err());
        Ok(())
    }
}
