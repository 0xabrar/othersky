//! Layer-shell rectangles are local to one output. X11 windows span the root.
use crate::{DesktopPixels, Primary, RunePoints, place::Screen};
use anyhow::{Result, ensure};
use othersky_desktops::Windows;
use rune::{Display, DisplayTarget, OverlayHandle, OverlayPlacement};
use std::sync::RwLock;
use x11rb::{
    protocol::{randr::ConnectionExt as _, xproto::ConnectionExt as _},
    rust_connection::RustConnection,
};

static OUTPUTS: RwLock<Vec<(Screen, DisplayTarget)>> = RwLock::new(Vec::new());

pub fn update(displays: &[Display], windows: Windows) {
    let mut all: Vec<_> = displays
        .iter()
        .filter(|d| d.size.0 > 0 && d.size.1 > 0)
        .collect();
    all.sort_by_key(|d| !d.primary);
    let Some(d) = all.first() else { return };
    let mut primary = Primary {
        origin: [d.position.0 as f32, d.position.1 as f32],
        scale: d.scale as f32,
        unit: match windows {
            Windows::Pixels | Windows::Xwayland => d.scale as f32,
            Windows::PerScreen => 1.,
        },
    };
    let mut outputs = vec![];
    if windows != Windows::Pixels {
        // wl_output only reports integer scales. xdg-output knows the actual logical area.
        let (monitors, main) = othersky_wlr::Display::open()
            .map(|d| (d.monitors(), d.state.primary))
            .unwrap_or_default();
        if windows == Windows::Xwayland && !monitors.is_empty() {
            let width = all
                .iter()
                .map(|d| d.position.0 as f32 + d.size.0 as f32)
                .fold(0., f32::max);
            let left = monitors.iter().map(|m| m.rect[0]).min().unwrap();
            let right = monitors
                .iter()
                .map(|m| m.rect[0] + m.rect[2])
                .max()
                .unwrap();
            let top = monitors.iter().map(|m| m.rect[1]).min().unwrap();
            primary = xwayland_primary(primary, width, [left, top, right - left]);
            outputs = monitors
                .into_iter()
                .map(|m| {
                    (
                        Screen {
                            id: m.name,
                            area: m.rect.map(|n| n as f32),
                        },
                        DisplayTarget::Primary,
                    )
                })
                .collect();
            outputs.sort_by_key(|(screen, _)| screen.area[..2] != primary.origin);
        } else {
            if let Some(main) = main {
                all.sort_by_key(|d| {
                    !monitors.iter().any(|m| {
                        m.name == main
                            && d.native_id() == Some(rune::NativeDisplayId::Wayland(m.global))
                    })
                });
            }
            primary.scale = 1.;
            for d in all {
                let logical = monitors
                    .iter()
                    .find(|m| d.native_id() == Some(rune::NativeDisplayId::Wayland(m.global)));
                let area = logical
                    .map(|m| m.rect.map(|n| n as f32))
                    .unwrap_or_else(|| d.native_bounds().map(|n| n.round() as f32));
                let id = logical
                    .map(|m| m.name.clone())
                    .or_else(|| d.name.clone())
                    .unwrap_or_else(|| {
                        format!("{}x{} at {},{}", area[2], area[3], area[0], area[1])
                    });
                outputs.push((
                    Screen { id, area },
                    d.id.clone().map(DisplayTarget::Id).unwrap_or_default(),
                ));
            }
        }
    }
    let mut stored = OUTPUTS.write().expect("displays");
    *crate::PRIMARY.write().expect("display lock") = primary;
    *stored = outputs;
}

// Mutter may expose one or two X pixels per logical pixel, independently of Xft DPI. What is left
// of the DPI is the person's text size, and our windows grow with it.
fn xwayland_primary(x: Primary, width: f32, [left, top, logical]: [i32; 3]) -> Primary {
    let ratio = width / logical as f32;
    let scale = x.scale / ratio;
    Primary {
        origin: [
            left as f32 + x.origin[0] / ratio,
            top as f32 + x.origin[1] / ratio,
        ],
        scale,
        unit: scale,
    }
}

/// The whole desktop and each screen, in points. X11 is asked, where there is one.
pub fn screens(x11: Option<(&RustConnection, u32)>) -> Result<([f32; 2], Vec<Screen>)> {
    let (size, mut screens) = in_pixels(x11)?;
    let unit = unit();
    for s in &mut screens {
        s.area = s.area.map(|v| v / unit)
    }
    Ok((size.map(|v| v / unit), screens))
}
fn in_pixels(x11: Option<(&RustConnection, u32)>) -> Result<([f32; 2], Vec<Screen>)> {
    if let Some((conn, root)) = x11 {
        let g = conn.get_geometry(root)?.reply()?;
        let size = [g.width.into(), g.height.into()];
        return Ok((size, monitors(conn, root, size)));
    }
    let screens: Vec<_> = OUTPUTS
        .read()
        .expect("displays")
        .iter()
        .map(|(s, _)| s.clone())
        .collect();
    ensure!(!screens.is_empty(), "No screen");
    let size = [0, 1].map(|i| {
        screens
            .iter()
            .map(|s| s.area[i] + s.area[i + 2])
            .fold(0., f32::max)
            - screens.iter().map(|s| s.area[i]).fold(0., f32::min)
    });
    Ok((size, screens))
}
/// Every screen, the main one first. The sky can live on one that isn't being shared.
fn monitors(conn: &RustConnection, root: u32, size: [f32; 2]) -> Vec<Screen> {
    let mut all = conn
        .randr_get_monitors(root, true)
        .ok()
        .and_then(|r| r.reply().ok())
        .map_or(vec![], |r| r.monitors);
    all.sort_by_key(|m| !m.primary);
    let mut screens: Vec<_> = all
        .into_iter()
        .filter(|m| m.width > 0 && m.height > 0)
        .map(|m| Screen {
            id: conn
                .get_atom_name(m.name)
                .ok()
                .and_then(|r| r.reply().ok())
                .and_then(|r| String::from_utf8(r.name).ok())
                .unwrap_or_default(),
            area: [m.x.into(), m.y.into(), m.width.into(), m.height.into()],
        })
        .collect();
    if screens.is_empty() {
        screens.push(Screen {
            id: String::new(),
            area: [0., 0., size[0], size[1]],
        })
    }
    screens
}

fn local(
    outputs: &[(Screen, DisplayTarget)],
    bounds: [f32; 4],
) -> Option<(&DisplayTarget, RunePoints)> {
    let [x, y, w, h] = bounds;
    let (screen, target) = outputs
        .iter()
        .find(|(s, _)| {
            let [a, b, width, height] = s.area;
            (a..a + width).contains(&(x + w / 2.)) && (b..b + height).contains(&(y + h / 2.))
        })
        .or_else(|| outputs.first())?;
    let [a, b, ..] = screen.area;
    Some((target, RunePoints([x - a, y - b, w, h])))
}

/// Screens of 1920 by 1080, by name and where they begin.
#[cfg(test)]
pub fn pretend(screens: &[(&str, f32)]) {
    let screen = |&(id, x): &(&str, f32)| Screen {
        id: id.into(),
        area: [x, 0., 1920., 1080.],
    };
    *OUTPUTS.write().unwrap() = screens
        .iter()
        .map(|s| (screen(s), DisplayTarget::Primary))
        .collect();
}

/// How many desktop pixels one point of our windows covers. X11 counts in pixels, whatever the
/// display's scale. Wayland's desktop already counts in points, and on GNOME only a larger text
/// size makes ours bigger.
pub fn unit() -> f32 {
    Primary::current().unit
}

/// A point of a window that lies at `origin`, on the desktop.
pub fn on_desktop(origin: [f32; 2], point: [f32; 2]) -> [f32; 2] {
    let scale = Primary::current().scale / unit();
    [0, 1].map(|i| origin[i] + point[i] * scale)
}

/// The same layout with its desktop side in points.
pub fn in_points(mut layout: othersky_core::Layout) -> othersky_core::Layout {
    let unit = unit();
    layout.screen.desktop = layout
        .screen
        .desktop
        .map(|v| (v as f32 / unit).round() as i32);
    layout
}

/// Puts a window somewhere on the desktop, in points.
pub fn place<T: 'static>(window: &OverlayHandle<T>, bounds: [f32; 4]) {
    let unit = unit();
    place_pixels(window, bounds.map(|v| v * unit))
}
pub fn place_pixels<T: 'static>(window: &OverlayHandle<T>, bounds: [f32; 4]) {
    let outputs = OUTPUTS.read().expect("displays");
    let RunePoints([x, y, width, height]) = if let Some((target, points)) = local(&outputs, bounds)
    {
        if *target == DisplayTarget::Primary {
            Primary::current().points(DesktopPixels(bounds))
        } else {
            window.set_display(target.clone());
            points
        }
    } else {
        Primary::current().points(DesktopPixels(bounds))
    };
    window.set_placement(Some(OverlayPlacement::Rect {
        x,
        y,
        width,
        height,
    }));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gnome_scales_host_and_logical_coordinates_once() {
        for (width, logical, dpi) in [(1920., 1920, 1.), (1280., 1280, 2.), (1920., 960, 2.)] {
            let host = xwayland_primary(
                Primary {
                    origin: [0.; 2],
                    scale: dpi,
                    unit: 1.,
                },
                width,
                [0, 0, logical],
            );
            let RunePoints([x, _, w, _]) =
                host.points(DesktopPixels([logical as f32 / 2., 0., 44., 44.]));
            assert_eq!(x * dpi, width / 2.);
            assert_eq!(w * dpi, 44. * width / logical as f32);
        }
    }
    #[test]
    fn on_gnome_only_the_text_size_makes_our_windows_bigger() {
        // The width X11 has, the width the desktop has, and the DPI's scale.
        for (width, logical, dpi, unit) in [
            (1920., 1920, 1., 1.),
            (3840., 1920, 2., 1.),
            (1920., 1920, 1.25, 1.25),
            (3840., 1920, 2.5, 1.25),
        ] {
            let x = Primary {
                origin: [0.; 2],
                scale: dpi,
                unit: dpi,
            };
            let ours = xwayland_primary(x, width, [0, 0, logical]);
            assert_eq!(ours.unit, unit);
            // Rune shifts clicks in a zoomed view, so the view must not need zooming.
            assert_eq!(ours.unit, ours.scale);
        }
    }
    #[test]
    fn layer_margins_use_the_center_output_even_when_the_window_overhangs() {
        let screens = [
            ([0., 0., 1920., 1080.], DisplayTarget::Primary),
            ([-1280., -100., 1280., 720.], DisplayTarget::UnderPointer),
        ]
        .map(|(area, target)| {
            (
                Screen {
                    id: String::new(),
                    area,
                },
                target,
            )
        });
        let (target, RunePoints(rect)) = local(&screens, [-470., -155., 880., 214.]).unwrap();
        assert_eq!(*target, DisplayTarget::UnderPointer);
        assert_eq!(rect, [810., -55., 880., 214.]);
    }
    #[test]
    fn only_x11_converts_desktop_pixels_to_points() {
        let rect = DesktopPixels([1920., 150., 480., 630.]);
        let primary = Primary {
            origin: [1800., 0.],
            scale: 1.5,
            unit: 1.5,
        };
        assert_eq!(primary.points(rect).0, [80., 100., 320., 420.]);
        let screens = [(
            Screen {
                id: String::new(),
                area: [1800., 0., 1280., 720.],
            },
            DisplayTarget::Primary,
        )];
        assert_eq!(
            local(&screens, rect.0).unwrap().1.0,
            [120., 150., 480., 630.]
        );
    }
}
