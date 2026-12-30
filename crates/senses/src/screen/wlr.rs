mod frame;
use super::*;
use othersky_desktops::Quirks;
use othersky_wlr::{Display, Monitor};
use std::time::{Duration, Instant};
use tokio_util::sync::CancellationToken;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Protocol {
    Ext,
    Screencopy,
}

fn choose(source: bool, copy: bool, screencopy: bool) -> Option<Protocol> {
    if source && copy {
        Some(Protocol::Ext)
    } else {
        screencopy.then_some(Protocol::Screencopy)
    }
}

fn output(m: &Monitor) -> othersky_core::Screen {
    let [_, _, w, h] = m.rect;
    othersky_core::Screen {
        id: m.name.clone(),
        name: format!("{} ({w} × {h})", m.name),
        desktop: m.rect,
    }
}
pub(super) fn screens() -> Result<Vec<Device>> {
    let display = Display::open()?;
    let mut monitors = display.monitors();
    let main = display
        .state
        .primary
        .or_else(Quirks::current().focused_screen);
    monitors.sort_by_key(|m| Some(&m.name) != main.as_ref());
    Ok(monitors
        .iter()
        .map(output)
        .map(|o| Device {
            id: o.id,
            name: o.name,
        })
        .collect())
}
fn selected(monitors: &[Monitor], id: &str, epoch: u64) -> Result<Layout> {
    let shared = monitors.iter().find(|m| m.name == id).ok_or(Unplugged)?;
    layout(output(shared), epoch)
}
pub(super) struct Screen {
    display: Display,
    protocol: Protocol,
    monitors: Vec<Monitor>,
    layout: Layout,
    last: Option<Picture>,
}
impl Screen {
    pub(super) fn open(share: &Share, stop: &CancellationToken) -> Result<Self> {
        let display = Display::open()?;
        let monitors = display.monitors();
        let protocol = choose(
            display.state.sources.is_some(),
            display.state.capture.is_some(),
            display.state.copy.is_some(),
        )
        .context("No Wayland screen capture")?;
        ensure!(display.state.shm.is_some(), "No shared memory");
        // Pin the choice. Following later focus changes could expose a private screen.
        let id = match share {
            Share::One(name) => name.clone(),
            Share::Primary => (Quirks::current().focused_screen)()
                .filter(|n| monitors.iter().any(|m| m.name == *n))
                .unwrap_or_else(|| monitors[0].name.clone()),
        };
        let layout = selected(&monitors, &id, 1)?;
        let screen = Self {
            display,
            protocol,
            monitors,
            layout,
            last: None,
        };
        // A compositor may wait for consent on the first frame. Do not announce
        // the layout or start the connection until that request has finished.
        screen.capture(Some((Instant::now() + Duration::from_secs(120), stop)))?;
        Ok(screen)
    }
    fn capture(&self, startup: Option<(Instant, &CancellationToken)>) -> Result<Vec<u8>> {
        let size = self.layout.size;
        let mut canvas = if startup.is_some() {
            Vec::new()
        } else {
            vec![0; size[0] as usize * size[1] as usize * 4]
        };
        let shared = self
            .monitors
            .iter()
            .find(|m| m.name == self.layout.screen.id)
            .context("Output removed")?;
        frame::capture(
            &self.display,
            self.protocol,
            shared,
            &mut canvas,
            size,
            startup,
        )?;
        Ok(canvas)
    }
    fn changed(&mut self) -> Result<bool> {
        if let Err(error) = self.display.sync() {
            // Unplugging between sync and create_source can disconnect this
            // capture client before it receives the output removal event.
            if self.display.conn.protocol_error().is_none() {
                return Err(error);
            }
            let display = Display::open()?;
            if display.monitors() == self.monitors {
                return Err(error);
            }
            self.display = display;
        }
        let monitors = self.display.monitors();
        if monitors == self.monitors {
            return Ok(false);
        }
        self.layout = selected(&monitors, &self.layout.screen.id, self.layout.epoch + 1)?;
        self.monitors = monitors;
        self.last = None;
        Ok(true)
    }
}
impl Backend for Screen {
    fn layout(&self) -> &Layout {
        &self.layout
    }
    fn take(&mut self) -> Result<Look> {
        if self.changed()? {
            return Ok(Look::Moved(self.layout.clone()));
        }
        let size = self.layout.size;
        let result = self.capture(None);
        if self.changed()? {
            return Ok(Look::Moved(self.layout.clone()));
        }
        let canvas = result?;
        let pixels = crate::pixels::i420(&canvas, size[0] as usize);
        if self
            .last
            .as_ref()
            .is_some_and(|p| p.pixels.as_ref() == pixels)
        {
            return Ok(Look::Same);
        }
        let picture = Picture {
            size,
            epoch: self.layout.epoch,
            pixels: pixels.into(),
        };
        self.last = Some(picture.clone());
        Ok(Look::New(picture))
    }
}

#[test]
fn shared_coordinates_are_logical() {
    for scale in [1.0f32, 1.25, 1.5, 2.] {
        for transform in 0..8 {
            let (w, h) = if transform % 2 == 1 {
                (960, 1600)
            } else {
                (1600, 960)
            };
            let a = Monitor {
                global: 1,
                name: "a".into(),
                rect: [-320, -h, w, h],
                mode: [1600, 960].map(|v| (v as f32 * scale) as i32),
                scale: scale.ceil() as i32,
                transform,
            };
            let b = Monitor {
                global: 2,
                name: "b".into(),
                rect: [-320, 0, 1920, 1080],
                mode: [1920, 1080],
                scale: 1,
                transform: 0,
            };
            let both = [a, b];
            for m in &both {
                let l = selected(&both, &m.name, 1).unwrap();
                let [x, y, w, h] = m.rect;
                for point in [[x, y], [x + w / 2, y + h / 2], [x + w - 1, y + h - 1]] {
                    let p = point.map(|v| v as f32);
                    let back = l.to_desktop(l.to_picture(p).unwrap()).unwrap();
                    assert_eq!(back.map(f32::round), p);
                }
            }
            let one = selected(&both, "a", 2).unwrap();
            assert_eq!(one.epoch, 2);
            assert_eq!(one.to_picture([0., 0.]), None);
            let gone = selected(&both[1..], "a", 3).unwrap_err();
            assert!(gone.is::<Unplugged>());
            let restored = selected(&both, "a", 4).unwrap();
            assert_eq!(restored.screen, one.screen);
            assert!(selected(&[], "a", 5).is_err());

            // Choosing the second output moves the picture origin to that screen.
            let second = selected(&both, "b", 4).unwrap();
            assert_eq!(second.screen.id, "b");
            assert_eq!(second.to_desktop([0., 0.]), Some([-320., 0.]));
            assert_eq!(second.to_picture([-320., -1.]), None);
        }
    }
}

#[test]
fn prefer_complete_ext_pair() {
    for source in [false, true] {
        for copy in [false, true] {
            for legacy in [false, true] {
                let expected = match (source, copy, legacy) {
                    (true, true, _) => Some(Protocol::Ext),
                    (_, _, true) => Some(Protocol::Screencopy),
                    _ => None,
                };
                assert_eq!(choose(source, copy, legacy), expected);
            }
        }
    }
}
