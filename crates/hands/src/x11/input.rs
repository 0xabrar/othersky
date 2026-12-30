use super::*;
use x11rb::protocol::{Event, xinput as xi};

struct Sources(Vec<u16>);
impl Sources {
    fn open(c: &RustConnection, root: Window, mask: xi::XIEventMask) -> Result<Self> {
        xi::xi_query_version(c, 2, 1)?.reply()?;
        xi::xi_select_events(
            c,
            root,
            &[
                xi::EventMask {
                    deviceid: 1,
                    mask: vec![mask],
                },
                xi::EventMask {
                    deviceid: 0,
                    mask: vec![xi::XIEventMask::HIERARCHY],
                },
            ],
        )?
        .check()?;
        Self::read(c)
    }
    fn read(c: &RustConnection) -> Result<Self> {
        let ids = xi::xi_query_device(c, 0u16)?
            .reply()?
            .infos
            .into_iter()
            .filter(|d| {
                matches!(
                    d.type_,
                    xi::DeviceType::SLAVE_POINTER | xi::DeviceType::SLAVE_KEYBOARD
                ) && !d.name.windows(5).any(|s| s == b"XTEST")
            })
            .map(|d| d.deviceid)
            .collect();
        Ok(Self(ids))
    }
    fn real(&mut self, c: &RustConnection, event: &Event) -> Result<bool> {
        let source = match event {
            Event::XinputHierarchy(_) => {
                *self = Self::read(c)?;
                return Ok(false);
            }
            Event::XinputRawMotion(m) => m.sourceid,
            Event::XinputRawButtonPress(b) => b.sourceid,
            Event::XinputRawKeyPress(k) if !k.flags.contains(xi::KeyEventFlags::KEY_REPEAT) => {
                k.sourceid
            }
            _ => return Ok(false),
        };
        Ok(self.0.contains(&source))
    }
}

/// Poll on the app thread for physical presses of the selected X11 keycodes.
/// This connection never grabs keys and never injects input.
pub struct RealKeys {
    conn: RustConnection,
    sources: Sources,
    chosen: Vec<u8>,
}
impl RealKeys {
    pub fn open(keycodes: &[u8]) -> Result<Self> {
        let (conn, screen) = x11rb::connect(None)?;
        let sources = Sources::open(
            &conn,
            conn.setup().roots[screen].root,
            xi::XIEventMask::RAW_KEY_PRESS,
        )?;
        Ok(Self {
            conn,
            sources,
            chosen: keycodes.to_vec(),
        })
    }
    pub fn poll(&mut self) -> Result<Vec<u8>> {
        let mut presses = vec![];
        while let Some(event) = self.conn.poll_for_event()? {
            if self.sources.real(&self.conn, &event)?
                && let Event::XinputRawKeyPress(k) = event
                && let Ok(code) = u8::try_from(k.detail)
                && self.chosen.contains(&code)
            {
                presses.push(code);
            }
        }
        Ok(presses)
    }
}

pub(super) struct Monitor {
    sources: Sources,
    clock: Window,
    person: Person,
}
impl Monitor {
    pub fn open(c: &RustConnection, root: Window) -> Result<Self> {
        let sources = Sources::open(
            c,
            root,
            xi::XIEventMask::RAW_MOTION
                | xi::XIEventMask::RAW_KEY_PRESS
                | xi::XIEventMask::RAW_BUTTON_PRESS,
        )?;
        let clock = c.generate_id()?;
        c.create_window(
            0,
            clock,
            root,
            0,
            0,
            1,
            1,
            0,
            WindowClass::INPUT_ONLY,
            0,
            &CreateWindowAux::new().event_mask(EventMask::PROPERTY_CHANGE),
        )?
        .check()?;
        Ok(Self {
            sources,
            clock,
            person: Person::default(),
        })
    }
    pub fn person(&self) -> Person {
        self.person
    }
    pub fn update(&mut self, c: &RustConnection) -> Result<bool> {
        // A poll may follow a long command. Date queued input against the X server clock. Ours is
        // read first, and a millisecond is taken off for rounding, so input is never dated late.
        // The Tab that allows an action must not look as if it came after it.
        let now = Instant::now();
        c.change_property(
            PropMode::REPLACE,
            self.clock,
            AtomEnum::WM_NAME,
            AtomEnum::STRING,
            8,
            0,
            &[],
        )?
        .check()?;
        let mut moved = None;
        let mut acted = None;
        while let Some(e) = c.poll_for_event()? {
            if let Event::PropertyNotify(p) = &e
                && p.window == self.clock
            {
                let at = |time| {
                    let ago = u64::from(p.time.wrapping_sub(time)) + 1;
                    now.checked_sub(Duration::from_millis(ago))
                };
                if moved.is_some() {
                    self.person.moved = moved.and_then(at)
                }
                if acted.is_some() {
                    self.person.acted = acted.and_then(at)
                }
                break;
            }
            if self.sources.real(c, &e)? {
                match e {
                    Event::XinputRawMotion(m) => moved = Some(m.time),
                    Event::XinputRawKeyPress(k) => acted = Some(k.time),
                    Event::XinputRawButtonPress(b) => {
                        moved = Some(b.time);
                        if !(4..=7).contains(&b.detail) {
                            acted = Some(b.time)
                        }
                    }
                    _ => (),
                }
            }
        }
        Ok(moved.is_some())
    }
}
