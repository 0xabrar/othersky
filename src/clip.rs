//! Without a compositor, X paints transparent pixels black. Limit each
//! overlay to its visible parts. Rune still owns its separate input shape.
use crate::answers::Sheet;
use anyhow::Result;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};
use x11rb::{
    connection::Connection,
    protocol::{
        Event,
        shape::{self, SK, SO},
        xfixes::{self, SelectionEventMask as Mask},
        xproto::*,
    },
    rust_connection::RustConnection,
};

pub struct Clip {
    c: RustConnection,
    ink: Mutex<Option<Window>>,
    root: Window,
    pid: Atom,
    selection: Atom,
}

#[derive(Clone, Copy)]
enum Overlay {
    Ink,
    Pointer,
    Card,
    Sky,
    Pill,
}

impl Clip {
    pub fn watch(sheet: Arc<Mutex<Sheet>>) -> Result<Arc<Self>> {
        let (c, n) = x11rb::connect(None)?;
        let root = c.setup().roots[n].root;
        let selection = c
            .intern_atom(false, format!("_NET_WM_CM_S{n}").as_bytes())?
            .reply()?
            .atom;
        let pid = c.intern_atom(false, b"_NET_WM_PID")?.reply()?.atom;
        xfixes::query_version(&c, 2, 0)?.reply()?;
        xfixes::select_selection_input(
            &c,
            root,
            selection,
            Mask::SET_SELECTION_OWNER
                | Mask::SELECTION_WINDOW_DESTROY
                | Mask::SELECTION_CLIENT_CLOSE,
        )?
        .check()?;
        c.change_window_attributes(
            root,
            &ChangeWindowAttributesAux::new().event_mask(EventMask::SUBSTRUCTURE_NOTIFY),
        )?
        .check()?;
        let mut clip = c.get_selection_owner(selection)?.reply()?.owner == 0;
        let this = Arc::new(Self {
            c,
            root,
            pid,
            selection,
            ink: Mutex::new(None),
        });
        let owner = this.clone();
        std::thread::spawn(move || {
            let c = &owner.c;
            let mut windows = HashMap::new();

            while let Ok(event) = c.wait_for_event() {
                match event {
                    Event::XfixesSelectionNotify(e) if e.selection == selection => {
                        clip = e.owner == 0;
                        for (&id, &kind) in &windows {
                            let _ = owner.apply(id, kind, clip, &sheet);
                        }
                    }
                    Event::MapNotify(e) if e.override_redirect => {
                        let id = e.window;
                        if let Ok(Some(kind)) = identify(c, id, pid) {
                            windows.insert(id, kind);
                            let _ = owner.apply(id, kind, clip, &sheet);
                        }
                    }
                    Event::DestroyNotify(e) => {
                        if let Some(Overlay::Ink) = windows.remove(&e.window) {
                            *owner.ink.lock().unwrap() = None;
                        }
                    }
                    Event::ShapeNotify(e) if clip && e.shape_kind == SK::INPUT => {
                        if let Some(&kind) = windows.get(&e.affected_window) {
                            let _ = owner.interactive(e.affected_window, kind);
                        }
                    }
                    _ => continue,
                }
                let _ = c.flush();
            }
        });
        Ok(this)
    }

    fn apply(&self, id: Window, kind: Overlay, clip: bool, sheet: &Mutex<Sheet>) -> Result<()> {
        if matches!(kind, Overlay::Ink) {
            *self.ink.lock().unwrap() = clip.then_some(id);
            if clip {
                self.update(&sheet.lock().unwrap());
                return Ok(());
            }
        } else if !matches!(kind, Overlay::Pointer) {
            shape::select_input(&self.c, id, clip)?;
        }
        if !clip {
            shape::mask(&self.c, SO::SET, SK::BOUNDING, id, 0, 0, 0u32)?;
        } else if matches!(kind, Overlay::Pointer) {
            let w = self.c.get_geometry(id)?.reply()?.width as f32;
            let mut mask = Vec::new();
            rounded(&mut mask, [w * 0.39, w * 0.39, w * 0.33, w * 0.33], w);
            self.set(id, &mask)?;
        } else {
            self.interactive(id, kind)?;
        }
        Ok(())
    }

    fn interactive(&self, id: Window, kind: Overlay) -> Result<()> {
        let rects = shape::get_rectangles(&self.c, id, SK::INPUT)?
            .reply()?
            .rectangles;
        let mut mask = Vec::new();
        for r in rects {
            let [x, mut y, w, mut h] = [r.x as f32, r.y as f32, r.width as f32, r.height as f32];
            // The bridge to the buttons is clickable but invisible.
            if matches!(kind, Overlay::Sky) && h > w {
                if y < crate::place::WINDOW[1] * crate::outputs::unit() / 2. - w / 2. - 1. {
                    y += h - w;
                }
                h = w;
            }
            let radius = if matches!(kind, Overlay::Card) {
                20. * crate::outputs::unit()
            } else {
                h.min(w) / 2.
            };
            rounded(&mut mask, [x, y, w, h], radius)
        }
        self.set(id, &mask)
    }

    // The first map of the prewarmed full-screen window must already
    // be clipped. Waiting for MapNotify allows a black frame through.
    pub fn before_show(&self) -> Result<()> {
        let mut ink = self.ink.lock().unwrap();
        if ink.is_none() && self.c.get_selection_owner(self.selection)?.reply()?.owner == 0 {
            for id in self
                .c
                .query_tree(self.root)?
                .reply()?
                .children
                .into_iter()
                .rev()
            {
                if let Ok(Some(Overlay::Ink)) = identify(&self.c, id, self.pid) {
                    shape::rectangles(
                        &self.c,
                        SO::SET,
                        SK::BOUNDING,
                        ClipOrdering::UNSORTED,
                        id,
                        0,
                        0,
                        &[],
                    )?
                    .check()?;
                    *ink = Some(id);
                    break;
                }
            }
        }
        Ok(())
    }

    pub fn update(&self, sheet: &Sheet) {
        if let Some(id) = *self.ink.lock().unwrap() {
            let _ = self.set(id, &sheet.mask());
            let _ = self.c.flush();
        }
    }

    fn set(&self, id: Window, rects: &[Rectangle]) -> Result<()> {
        // Even a server without BIG-REQUESTS accepts 8,000 X rectangles.
        let mut parts = rects.chunks(8000);
        shape::rectangles(
            &self.c,
            SO::SET,
            SK::BOUNDING,
            ClipOrdering::UNSORTED,
            id,
            0,
            0,
            parts.next().unwrap_or_default(),
        )?;
        for part in parts {
            shape::rectangles(
                &self.c,
                SO::UNION,
                SK::BOUNDING,
                ClipOrdering::UNSORTED,
                id,
                0,
                0,
                part,
            )?;
        }
        Ok(())
    }
}

fn identify(c: &RustConnection, id: Window, pid: Atom) -> Result<Option<Overlay>> {
    let title = c
        .get_property(false, id, AtomEnum::WM_NAME, AtomEnum::ANY, 0, 32)?
        .reply()?;
    let kind = match title.value.as_slice() {
        b"Othersky ink" => Overlay::Ink,
        b"Othersky sky" => Overlay::Sky,
        b"Othersky settings" => Overlay::Card,
        b"Othersky pointer" => Overlay::Pointer,
        b"Othersky notice" | b"Othersky reply" => Overlay::Pill,
        _ => return Ok(None),
    };
    let own = c
        .get_property(false, id, pid, AtomEnum::CARDINAL, 0, 1)?
        .reply()?;
    Ok((own.value32().and_then(|mut v| v.next()) == Some(std::process::id())).then_some(kind))
}

pub fn rounded(out: &mut Vec<Rectangle>, [x, y, w, h]: [f32; 4], radius: f32) {
    let r = radius.min(w.min(h) / 2.) as u16;
    let (w, h) = (w.round() as u16, h.round() as u16);
    let (x, y) = (x.round() as i16, y.round() as i16);
    for row in 0..r {
        let d = (r - row) as f32 - 0.5;
        let cut = (r as f32 - ((r as f32).powi(2) - d * d).sqrt()).round() as u16;
        for dy in [row, h - row - 1] {
            out.push(Rectangle {
                x: x + cut as i16,
                y: y + dy as i16,
                width: w - 2 * cut,
                height: 1,
            });
        }
    }
    if h > 2 * r {
        out.push(Rectangle {
            x,
            y: y + r as i16,
            width: w,
            height: h - 2 * r,
        });
    }
}

/// One rectangle per opaque run. Round adjacent rows at the same boundary.
pub fn pixels([x, y]: [f32; 2], width: u32, rgba: &[u8], scale: f32) -> Vec<Rectangle> {
    let mut out = Vec::new();
    let device = |v: f32| (v * scale).round() as i16;
    for (j, row) in rgba.chunks_exact(width as usize * 4).enumerate() {
        let top = device(y + j as f32);
        let mut start = None;
        for (i, a) in row
            .iter()
            .skip(3)
            .step_by(4)
            .copied()
            .chain([0])
            .enumerate()
        {
            if a > 0 {
                start.get_or_insert(i);
            } else if let Some(left) = start.take() {
                let at = device(x + left as f32);
                out.push(Rectangle {
                    x: at,
                    y: top,
                    width: (device(x + i as f32) - at) as u16,
                    height: (device(y + j as f32 + 1.) - top) as u16,
                });
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ink_keeps_gaps_and_joins_fractional_rows() {
        let rgba: Vec<_> = [0, 255, 0, 1, 0, 255, 255, 255]
            .into_iter()
            .flat_map(|a| [0, 0, 0, a])
            .collect();
        let mask = pixels([2., 0.], 4, &rgba, 1.5);
        let runs: Vec<_> = mask.iter().map(|r| (r.x, r.y, r.width, r.height)).collect();
        assert_eq!(runs, [(5, 0, 1, 2), (8, 0, 1, 2), (5, 2, 4, 1)]);
    }

    #[test]
    fn round_sky_covers_its_centre_but_not_the_corners() {
        let mut mask = vec![];
        rounded(&mut mask, [418., 85., 44., 44.], 22.);
        for y in 85..129 {
            let row = mask.iter().find(|r| r.y == y).unwrap();
            assert!(row.x <= 440 && row.x + row.width as i16 > 440);
            assert_eq!(row.x * 2 + row.width as i16, 880);
            if y == 85 || y == 128 {
                assert!(row.x > 418);
            }
        }
    }
}
