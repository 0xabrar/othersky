//! Skydive points at pixels of the picture it was sent. This is the only place that turns those
//! into desktop pixels and back.

/// The shared screen.
#[derive(Clone, Debug, PartialEq)]
pub struct Screen {
    pub id: String,
    pub name: String,
    /// Left, top, width and height on the desktop, in physical pixels.
    pub desktop: [i32; 4],
}

/// The layout of one picture, which always shows the whole screen. A new layout gets a new `epoch`,
/// and a point from an older epoch must never move the mouse.
#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    pub epoch: u64,
    pub size: [u32; 2],
    pub screen: Screen,
}

impl Layout {
    /// Nothing for a point outside the picture.
    pub fn to_desktop(&self, [x, y]: [f32; 2]) -> Option<[f32; 2]> {
        let [pw, ph] = self.size.map(|v| v as f32);
        let [dx, dy, dw, dh] = self.screen.desktop.map(|v| v as f32);
        let inside = x >= 0. && y >= 0. && x < pw && y < ph;
        inside.then(|| [dx + x * dw / pw, dy + y * dh / ph])
    }
    /// Nothing for a point outside the shared screen.
    pub fn to_picture(&self, [x, y]: [f32; 2]) -> Option<[f32; 2]> {
        let [pw, ph] = self.size.map(|v| v as f32);
        let [dx, dy, dw, dh] = self.screen.desktop.map(|v| v as f32);
        let inside = x >= dx && y >= dy && x < dx + dw && y < dy + dh;
        inside.then(|| [(x - dx) * pw / dw, (y - dy) * ph / dh])
    }
    /// How many desktop pixels one picture pixel covers.
    pub fn scale(&self) -> f32 {
        self.screen.desktop[2] as f32 / self.size[0] as f32
    }
}

/// One captured picture: planar I420, both sides even.
#[derive(Clone, PartialEq)]
pub struct Picture {
    pub size: [u32; 2],
    pub epoch: u64,
    pub pixels: std::sync::Arc<[u8]>,
}
// Whatever is on the screen is private, so it never reaches a log.
impl std::fmt::Debug for Picture {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(
            f,
            "Picture({}x{}, epoch {})",
            self.size[0], self.size[1], self.epoch
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn points_land_where_they_were_seen_and_nowhere_else() {
        let l = Layout {
            epoch: 1,
            size: [960, 540],
            screen: Screen {
                id: "left".into(),
                name: "left".into(),
                desktop: [-3840, 100, 3840, 2160],
            },
        };
        assert_eq!(l.to_desktop([0., 0.]), Some([-3840., 100.]));
        assert_eq!(l.to_desktop([480., 270.]), Some([-1920., 1180.]));
        assert_eq!(l.to_picture([-1920., 1180.]), Some([480., 270.]));
        for outside in [[-1., 0.], [960., 0.], [0., 540.]] {
            assert_eq!(l.to_desktop(outside), None);
        }
        for outside in [[-3841., 100.], [0., 100.], [-1., 99.], [-1., 2260.]] {
            assert_eq!(l.to_picture(outside), None);
        }
        assert_eq!(l.scale(), 4.);
    }
}
