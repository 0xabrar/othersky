//! X11: shared memory for the picture, and Damage to know when it changed.
use super::{Backend, Look, Unplugged, layout};
use crate::pixels;
use anyhow::{Result, ensure};
use othersky_core::{Device, Layout, Picture, Share};
use rustix::mm::{MapFlags, ProtFlags, mmap, munmap};
use x11rb::{
    connection::Connection,
    protocol::{
        Event,
        damage::{ConnectionExt as _, ReportLevel},
        randr::{ConnectionExt as _, MonitorInfo},
        shm::ConnectionExt as _,
        xfixes::ConnectionExt as _,
        xproto::{ConnectionExt as _, ImageFormat, ImageOrder},
    },
    rust_connection::RustConnection,
};

struct Segment {
    id: u32,
    address: usize,
    len: usize,
}
impl Segment {
    fn attach(c: &RustConnection, len: usize) -> Result<Self> {
        let id = c.generate_id()?;
        let fd = c
            .shm_create_segment(id, len.try_into()?, false)?
            .reply()?
            .shm_fd;
        // The local X server owns the segment. We read only after GetImage replies,
        // and never issue another write while the mapping is borrowed.
        let address = unsafe {
            mmap(
                std::ptr::null_mut(),
                len,
                ProtFlags::READ | ProtFlags::WRITE,
                MapFlags::SHARED,
                fd,
                0,
            )?
        } as usize;
        Ok(Self { id, address, len })
    }
    fn capture(&mut self, c: &RustConnection, root: u32, [x, y, w, h]: [i32; 4]) -> Result<()> {
        let reply = c
            .shm_get_image(
                root,
                x.try_into()?,
                y.try_into()?,
                w.try_into()?,
                h.try_into()?,
                u32::MAX,
                ImageFormat::Z_PIXMAP.into(),
                self.id,
                0,
            )?
            .reply()?;
        ensure!(reply.size == (w * h * 4) as u32, "Unexpected screen format");
        Ok(())
    }
    fn data(&mut self) -> &mut [u8] {
        // The exclusive borrow lasts until conversion finishes.
        unsafe { std::slice::from_raw_parts_mut(self.address as *mut u8, self.len) }
    }
}
impl Drop for Segment {
    fn drop(&mut self) {
        unsafe {
            let _ = munmap(self.address as *mut _, self.len);
        }
    }
}

#[derive(PartialEq)]
struct Setup {
    monitors: Vec<MonitorInfo>,
    config: u32,
}
fn setup(c: &RustConnection, root: u32) -> Result<Setup> {
    let monitors = c.randr_get_monitors(root, true)?;
    let resources = c.randr_get_screen_resources_current(root)?;
    Ok(Setup {
        monitors: monitors.reply()?.monitors,
        config: resources.reply()?.config_timestamp,
    })
}

fn outputs(c: &RustConnection, setup: &Setup) -> Result<Vec<othersky_core::Screen>> {
    let mut outputs = Vec::new();
    for m in &setup.monitors {
        let id = String::from_utf8(c.get_atom_name(m.name)?.reply()?.name)?;
        let desktop = [m.x.into(), m.y.into(), m.width.into(), m.height.into()];
        outputs.push(othersky_core::Screen {
            name: format!("{} ({} × {})", id, m.width, m.height),
            id,
            desktop,
        });
    }
    Ok(outputs)
}

pub(crate) fn screens() -> Result<Vec<Device>> {
    let (c, n) = x11rb::connect(None)?;
    c.randr_query_version(1, 5)?.reply()?;
    let mut setup = setup(&c, c.setup().roots[n].root)?;
    setup.monitors.sort_by_key(|m| !m.primary);
    Ok(outputs(&c, &setup)?
        .into_iter()
        .map(|o| Device {
            id: o.id,
            name: o.name,
        })
        .collect())
}

struct View {
    setup: Setup,
    layout: Layout,
    segment: Segment,
}
impl View {
    fn readback(&mut self, c: &RustConnection, root: u32) -> Result<()> {
        ensure!(setup(c, root)? == self.setup, "Screen setup changed");
        self.segment.capture(c, root, self.layout.screen.desktop)
    }
    fn new(c: &RustConnection, setup: Setup, share: &Share, epoch: u64) -> Result<Self> {
        let mut all = outputs(c, &setup)?;
        let screen = match share {
            Share::One(id) => all.into_iter().find(|o| o.id == *id).ok_or(Unplugged)?,
            Share::Primary => {
                let index = setup.monitors.iter().position(|m| m.primary).unwrap_or(0);
                ensure!(!all.is_empty(), "No screen");
                all.remove(index)
            }
        };
        let layout = layout(screen, epoch)?;
        let [_, _, w, h] = layout.screen.desktop;
        let segment = Segment::attach(c, (w * h * 4) as usize)?;
        Ok(Self {
            setup,
            layout,
            segment,
        })
    }
}

pub struct Screen {
    c: RustConnection,
    root: u32,
    view: View,
    damage: u32,
    cursor: Option<(i16, i16, u32)>,
    resizer: fast_image_resize::Resizer,
    last: Option<Picture>,
}
impl Screen {
    pub fn open(share: &Share) -> Result<Self> {
        let (c, n) = x11rb::connect(None)?;
        let s = &c.setup().roots[n];
        let root = s.root;
        ensure!(
            c.setup().image_byte_order == ImageOrder::LSB_FIRST
                && c.setup()
                    .pixmap_formats
                    .iter()
                    .any(|f| f.depth == s.root_depth && f.bits_per_pixel == 32)
                && s.allowed_depths
                    .iter()
                    .flat_map(|d| &d.visuals)
                    .any(|v| v.visual_id == s.root_visual
                        && [v.red_mask, v.green_mask, v.blue_mask] == [0xff0000, 0xff00, 0xff]),
            "Unsupported X11 visual"
        );
        c.randr_query_version(1, 5)?.reply()?;
        c.xfixes_query_version(5, 0)?.reply()?;
        c.damage_query_version(1, 1)?.reply()?;
        let damage = c.generate_id()?;
        c.damage_create(damage, root, ReportLevel::NON_EMPTY)?
            .check()?;
        let view = View::new(&c, setup(&c, root)?, share, 1)?;
        Ok(Self {
            c,
            root,
            view,
            damage,
            cursor: None,
            resizer: Default::default(),
            last: None,
        })
    }
    fn changed(&mut self) -> Result<bool> {
        let next = setup(&self.c, self.root)?;
        if next == self.view.setup {
            return Ok(false);
        }
        // Another screen may be the primary one by now. Stay with this one.
        let share = Share::One(self.layout().screen.id.clone());
        let view = View::new(&self.c, next, &share, self.layout().epoch + 1)?;
        self.c.shm_detach(self.view.segment.id)?;
        self.view = view;
        self.last = None;
        Ok(true)
    }
    fn capture(&mut self) -> Result<Look> {
        if self.changed()? {
            return Ok(Look::Moved(self.layout().clone()));
        }
        let cursor = self.c.xfixes_get_cursor_image()?.reply()?;
        let key = (cursor.x, cursor.y, cursor.cursor_serial);
        let mut dirty = self.last.is_none() || self.cursor != Some(key);
        while let Some(event) = self.c.poll_for_event()? {
            if matches!(event, Event::DamageNotify(_)) {
                dirty = true;
            }
        }
        if !dirty {
            return Ok(Look::Same);
        }
        self.c.damage_subtract(self.damage, 0u32, 0u32)?.check()?;
        let size = self.layout().size;
        let view = &mut self.view;
        // Keep RandR clients from reassigning the shared coordinates between
        // validation and readback. Release X before doing any pixel work.
        self.c.grab_server()?;
        let readback = view.readback(&self.c, self.root);
        self.c.ungrab_server()?.check()?;
        match readback {
            Ok(()) => (),
            Err(e) => {
                self.last = None;
                return if self.changed()? {
                    Ok(Look::Moved(self.layout().clone()))
                } else {
                    Err(e)
                };
            }
        };
        let pixels = pixels::convert(
            &mut self.resizer,
            view.segment.data(),
            &view.layout,
            &cursor,
        )?;
        if self.changed()? {
            return Ok(Look::Moved(self.layout().clone()));
        }
        self.cursor = Some(key);
        if self
            .last
            .as_ref()
            .is_some_and(|p| p.pixels.as_ref() == pixels)
        {
            return Ok(Look::Same);
        }
        let picture = Picture {
            size,
            epoch: self.layout().epoch,
            pixels: pixels.into(),
        };
        self.last = Some(picture.clone());
        Ok(Look::New(picture))
    }
}

impl Backend for Screen {
    fn layout(&self) -> &Layout {
        &self.view.layout
    }

    fn take(&mut self) -> Result<Look> {
        let look = self.capture();
        if look.is_err() {
            self.last = None;
        }
        look
    }
}
