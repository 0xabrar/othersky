//! What Skydive sees. `Screen` is the same on every desktop, and a backend takes the pictures.
mod portal;
mod wlr;
mod x11;

use anyhow::{Context, Result, ensure};

/// The shared screen is gone. Showing another one instead would be the person's choice to make.
#[derive(Debug)]
pub struct Unplugged;
impl std::fmt::Display for Unplugged {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("The shared screen was unplugged")
    }
}
impl std::error::Error for Unplugged {}
use othersky_core::{Desktop, Device, Layout, Picture, Share};

#[derive(Debug)]
pub enum Look {
    Same,
    New(Picture),
    Moved(Layout),
}

trait Backend: Send {
    fn layout(&self) -> &Layout;
    /// The next picture. `Moved` when a screen was plugged in, unplugged, turned or scaled. Then the
    /// epoch goes up, so no click is aimed with a picture of the old arrangement.
    fn take(&mut self) -> Result<Look>;
}

pub struct Screen(Box<dyn Backend>);
impl Screen {
    /// Blocks. Some desktops ask the person first.
    pub fn open(share: &Share) -> Result<Self> {
        Self::open_shared(
            share,
            &othersky_portal::Shared::new(share.clone(), Default::default()),
            &Default::default(),
        )
    }
    pub fn open_shared(
        share: &Share,
        portal: &othersky_portal::Shared,
        stop: &tokio_util::sync::CancellationToken,
    ) -> Result<Self> {
        Ok(Self(match Desktop::current() {
            Desktop::X11 => Box::new(x11::Screen::open(share)?),
            Desktop::Hyprland | Desktop::Niri | Desktop::Sway | Desktop::Other => {
                Box::new(wlr::Screen::open(share, stop)?)
            }
            Desktop::Gnome | Desktop::Kde => Box::new(portal::Screen::open(portal.open()?)?),
        }))
    }
    pub fn layout(&self) -> &Layout {
        self.0.layout()
    }
    pub fn take(&mut self) -> Result<Look> {
        self.0.take()
    }
}

pub(crate) fn screens() -> Result<Vec<Device>> {
    match Desktop::current() {
        Desktop::X11 => x11::screens(),
        Desktop::Hyprland | Desktop::Niri | Desktop::Sway | Desktop::Other => wlr::screens(),
        Desktop::Gnome => Ok(vec![]),
        Desktop::Kde => wlr::screens(),
    }
}

fn layout(screen: othersky_core::Screen, epoch: u64) -> Result<Layout> {
    let [_, _, w, h] = screen.desktop;
    ensure!(
        w >= 2 && h >= 2 && i64::from(w) * i64::from(h) <= 128 * 1024 * 1024,
        "Unsupported screen size"
    );
    // Skydive reads a 1920x1080 screen well at 1280x720. Give every screen that much detail, and a
    // very long one at most three times as many pixels.
    let room = f64::from(3 * 1280 * 720) / (f64::from(w) * f64::from(h));
    let ratio = (720. / f64::from(w.min(h))).min(room.sqrt()).min(1.);
    let size =
        [w, h].map(|v| (((f64::from(v) * ratio / 2.).round() as u32) * 2).clamp(2, v as u32 & !1));
    Ok(Layout {
        epoch,
        size,
        screen,
    })
}

#[test]
fn one_screen_fills_its_picture() {
    for (desktop, size) in [
        ([-1920, 40, 1920, 1080], [1280, 720]),
        ([0, 0, 3840, 2160], [1280, 720]),
        ([0, 0, 1024, 600], [1024, 600]),
        ([0, 0, 1025, 601], [1024, 600]),
        ([-1080, -120, 1080, 1920], [720, 1280]),
        ([0, 0, 1366, 768], [1280, 720]),
        ([0, 0, 3440, 1440], [1720, 720]),
        ([0, 0, 7680, 1080], [4434, 624]),
    ] {
        let screen = othersky_core::Screen {
            id: "a".into(),
            name: "a".into(),
            desktop,
        };
        let l = layout(screen, 1).unwrap();
        assert_eq!(l.size, size, "{desktop:?}");
        let [x, y, w, h] = desktop.map(|v| v as f32);
        let middle = [x + w / 2., y + h / 2.];
        assert_eq!(l.to_desktop([0., 0.]), Some([x, y]));
        assert_eq!(l.to_desktop(size.map(|v| v as f32 / 2.)), Some(middle));
        assert_eq!(l.to_picture([x - 1., y]), None);
        assert_eq!(l.to_picture([x + w, y]), None);
    }
}
