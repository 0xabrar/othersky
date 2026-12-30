//! What a real keyboard and mouse do, whoever has the focus.
use crate::{Bus, Msg};
use anyhow::{Context, Result};
use othersky_shortcuts::real_devices;
use std::{
    collections::HashSet,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use x11rb::{
    protocol::{Event, xinput as xi},
    rust_connection::RustConnection,
};

#[derive(Clone, Default)]
pub struct Watch {
    pub question: Arc<AtomicBool>,
    pub notes: Arc<AtomicBool>,
}
pub(super) struct Physical {
    ids: HashSet<u16>,
    held: HashSet<(u16, u32)>,
    last: Option<u32>,
    escape: u32,
    tab: u32,
    watch: Watch,
}

impl Physical {
    pub(super) fn open(
        c: &RustConnection,
        root: u32,
        names: &[String],
        watch: Watch,
    ) -> Result<Self> {
        let code = |name: &str| {
            names
                .iter()
                .position(|n| n == name)
                .context("Key unavailable")
                .map(|v| v as u32)
        };
        xi::xi_query_version(c, 2, 1)?.reply()?;
        xi::xi_select_events(
            c,
            root,
            &[
                xi::EventMask {
                    deviceid: xi::Device::ALL_MASTER.into(),
                    mask: vec![
                        xi::XIEventMask::RAW_KEY_PRESS
                            | xi::XIEventMask::RAW_KEY_RELEASE
                            | xi::XIEventMask::RAW_MOTION
                            | xi::XIEventMask::RAW_BUTTON_PRESS,
                    ],
                },
                xi::EventMask {
                    deviceid: xi::Device::ALL.into(),
                    mask: vec![xi::XIEventMask::HIERARCHY],
                },
            ],
        )?
        .check()?;
        let mut input = Self {
            ids: HashSet::new(),
            held: HashSet::new(),
            last: None,
            escape: code("Escape")?,
            tab: code("Tab")?,
            watch,
        };
        input.refresh(c);
        Ok(input)
    }
    fn refresh(&mut self, c: &RustConnection) {
        self.ids = real_devices(c);
        self.held.retain(|(id, _)| self.ids.contains(id));
    }
    pub(super) fn observe(&mut self, event: &Event, conn: &RustConnection, bus: &Bus) {
        match event {
            Event::XinputHierarchy(_) => self.refresh(conn),
            Event::XinputRawMotion(m) if self.watch.notes.load(Ordering::Relaxed) => {
                let _ = bus.send(Msg::Mouse(self.ids.contains(&m.sourceid)));
            }
            Event::XinputRawButtonPress(b)
                if othersky_hands::physical_button(conn, b.sourceid, 1)
                    .is_ok_and(|primary| u32::from(primary) == b.detail) =>
            {
                let _ = bus.send(Msg::Click(self.ids.contains(&b.sourceid)));
            }
            Event::XinputRawKeyRelease(k) if self.ids.contains(&k.sourceid) => {
                self.held.remove(&(k.sourceid, k.detail));
                self.last = Some(k.time);
            }
            Event::XinputRawKeyPress(k) => {
                if let Some(message) = self.press(k) {
                    let _ = bus.send(message);
                }
            }
            _ => {}
        }
    }
    fn press(&mut self, k: &xi::RawKeyPressEvent) -> Option<Msg> {
        if !self.ids.contains(&k.sourceid) {
            return None;
        }
        let quiet = self.last.is_none_or(|t| k.time.wrapping_sub(t) >= 800);
        self.last = Some(k.time);
        let alone = self.held.is_empty();
        self.held.insert((k.sourceid, k.detail));
        if !alone || k.flags.contains(xi::KeyEventFlags::KEY_REPEAT) {
            return None;
        }
        if self.watch.question.load(Ordering::Relaxed) {
            (quiet && (k.detail == self.tab || k.detail == self.escape))
                .then_some(Msg::ChoiceKey(k.detail == self.tab))
        } else {
            (k.detail == self.escape).then_some(Msg::Escape(k.time))
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn confirmation_ignores_synthetic_repeated_and_recent_keys() {
        let mut input = Physical {
            ids: HashSet::from([8]),
            held: HashSet::new(),
            last: Some(50),
            escape: 9,
            tab: 23,
            watch: Watch::default(),
        };
        input.watch.question.store(true, Ordering::Relaxed);
        let mut key = xi::RawKeyPressEvent {
            sourceid: 7,
            detail: 23,
            time: 849,
            ..Default::default()
        };
        assert!(input.press(&key).is_none());
        assert_eq!(input.last, Some(50));
        key.sourceid = 8;
        assert!(input.press(&key).is_none());
        input.held.clear();
        key.time += 800;
        assert!(matches!(input.press(&key), Some(Msg::ChoiceKey(true))));
        key.detail = 9;
        key.time += 900;
        assert!(input.press(&key).is_none());
        input.held.clear();
        key.flags = xi::KeyEventFlags::KEY_REPEAT;
        key.time += 900;
        assert!(input.press(&key).is_none());
        input.held.clear();
        key.flags = Default::default();
        key.time += 800;
        assert!(matches!(input.press(&key), Some(Msg::ChoiceKey(false))));
        input.watch.question.store(false, Ordering::Relaxed);
        input.held.clear();
        key.time += 100;
        assert!(matches!(input.press(&key), Some(Msg::Escape(_))));
    }
}
