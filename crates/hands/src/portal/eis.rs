use super::*;
use reis::{
    ei,
    event::{Connection, Device, DeviceCapability as Cap, EiEvent, Region},
};
use std::{
    collections::HashMap,
    fs::File,
    net::Shutdown,
    os::{
        fd::OwnedFd,
        unix::{fs::FileExt, net::UnixStream},
    },
    sync::mpsc,
};
use xkbcommon::xkb;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Stroke {
    /// An XKB code.
    pub code: u8,
    pub shift: bool,
    pub level3: bool,
}
type Map = HashMap<char, Stroke>;
fn map(source: String, group: u32, locked: u32) -> Result<Map> {
    let context = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
    let keymap = xkb::Keymap::new_from_string(
        &context,
        source,
        xkb::KEYMAP_FORMAT_TEXT_V1,
        xkb::KEYMAP_COMPILE_NO_FLAGS,
    )
    .context("Invalid compositor keymap")?;
    ensure!(group < keymap.num_layouts(), "Invalid layout group");
    let mut out = Map::new();
    for (shift, level3) in [(false, false), (true, false), (false, true), (true, true)] {
        let mut state = xkb::State::new(&keymap);
        state.update_mask(0, 0, locked, 0, 0, group);
        if level3 {
            let alt = xkb::Keycode::new(108);
            if state.key_get_one_sym(alt) != xkb::Keysym::ISO_Level3_Shift {
                continue;
            }
            state.update_key(alt, xkb::KeyDirection::Down);
        }
        if shift {
            let key = xkb::Keycode::new(50);
            if state.key_get_one_sym(key) != xkb::Keysym::Shift_L {
                continue;
            }
            state.update_key(key, xkb::KeyDirection::Down);
        }
        for raw in keymap.min_keycode().raw().max(8)..=keymap.max_keycode().raw().min(255) {
            let key = xkb::Keycode::new(raw);
            let text = state.key_get_utf8(key);
            let mut chars = text.chars();
            if let Some(ch) = chars.next()
                && chars.next().is_none()
                && !ch.is_control()
                && state.key_get_one_sym(key).key_char() == Some(ch)
            {
                out.entry(ch).or_insert(Stroke {
                    code: raw as u8,
                    shift,
                    level3,
                });
            }
        }
    }
    Ok(out)
}
fn keyboard(device: &Device, group: u32, locked: u32) -> Result<Map> {
    let keymap = device.keymap().context("Missing compositor keymap")?;
    ensure!(
        (1..=16 * 1024 * 1024).contains(&keymap.size),
        "Invalid keymap size"
    );
    let mut bytes = vec![0; keymap.size as usize];
    File::from(keymap.fd.try_clone()?).read_exact_at(&mut bytes, 0)?;
    if bytes.last() == Some(&0) {
        bytes.pop();
    }
    map(
        String::from_utf8(bytes).map_err(|_| anyhow::anyhow!("Invalid keymap"))?,
        group,
        locked,
    )
}
pub(super) struct Eis {
    socket: UnixStream,
    connection: Connection,
    events: mpsc::Receiver<EiEvent>,
    devices: Vec<Device>,
    sequence: u32,
    group: u32,
    locked: u32,
    pub keys: Map,
    pub revision: u64,
}
impl Drop for Eis {
    fn drop(&mut self) {
        for device in &self.devices {
            device.device().stop_emulating(self.connection.serial())
        }
        let _ = self.connection.flush();
        let _ = self.socket.shutdown(Shutdown::Both);
    }
}
impl Eis {
    pub fn open(fd: OwnedFd) -> Result<Self> {
        let socket = UnixStream::from(fd);
        let context = ei::Context::new(socket.try_clone()?)?;
        let (ready, handshake) = mpsc::sync_channel(1);
        let (tx, events) = mpsc::channel();
        thread::Builder::new()
            .name("othersky-eis".into())
            .spawn(move || {
                let Ok((conn, stream)) =
                    context.handshake_blocking("othersky", ei::handshake::ContextType::Sender)
                else {
                    return;
                };
                if ready.send(conn).is_err() {
                    return;
                }
                for event in stream {
                    let Ok(event) = event else { break };
                    if tx.send(event).is_err() {
                        break;
                    }
                }
            })?;
        let Ok(connection) = handshake.recv_timeout(Duration::from_secs(3)) else {
            let _ = socket.shutdown(Shutdown::Both);
            bail!("EIS handshake failed")
        };
        let mut eis = Self {
            socket,
            connection,
            events,
            devices: vec![],
            sequence: 0,
            group: 0,
            locked: 0,
            keys: Map::new(),
            revision: 0,
        };
        let deadline = Instant::now() + Duration::from_secs(3);
        while ![
            Cap::Keyboard,
            Cap::PointerAbsolute,
            Cap::Button,
            Cap::Scroll,
        ]
        .iter()
        .all(|&c| eis.devices.iter().any(|d| d.has_capability(c)))
        {
            let event = eis
                .events
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .context("EIS devices unavailable")?;
            eis.event(event)?;
        }
        eis.poll()?;
        Ok(eis)
    }
    fn event(&mut self, event: EiEvent) -> Result<()> {
        match event {
            EiEvent::SeatAdded(e) => e.seat.bind_capabilities(
                Cap::Keyboard | Cap::Button | Cap::Scroll | Cap::PointerAbsolute,
            ),
            EiEvent::DeviceResumed(e) => {
                if e.device.has_capability(Cap::Keyboard) {
                    self.keys = keyboard(&e.device, self.group, self.locked).unwrap_or_default();
                    self.revision += 1;
                }
                e.device
                    .device()
                    .start_emulating(self.connection.serial(), self.sequence);
                self.sequence = self.sequence.wrapping_add(1);
                self.devices.push(e.device);
            }
            EiEvent::KeyboardModifiers(e) if (self.group, self.locked) != (e.group, e.locked) => {
                self.group = e.group;
                self.locked = e.locked;
                self.keys = keyboard(&e.device, e.group, e.locked).unwrap_or_default();
                self.revision += 1;
            }
            EiEvent::DevicePaused(e) => self.remove(&e.device),
            EiEvent::DeviceRemoved(e) => self.remove(&e.device),
            EiEvent::Disconnected(_) => bail!("EIS closed"),
            _ => {}
        }
        self.connection.flush()?;
        Ok(())
    }
    fn remove(&mut self, device: &Device) {
        self.devices.retain(|d| d != device);
        if device.has_capability(Cap::Keyboard) {
            self.keys.clear();
            self.revision += 1;
        }
    }
    pub fn poll(&mut self) -> Result<()> {
        loop {
            match self.events.try_recv() {
                Ok(event) => self.event(event)?,
                Err(mpsc::TryRecvError::Empty) => return Ok(()),
                Err(_) => bail!("EIS disconnected"),
            }
        }
    }
    // A replacement absolute device carries the compositor's new logical geometry.
    pub fn update_regions(&self, grant: &Grant) -> bool {
        // The workspace crop is tied to the compositor's original output. A
        // changed EIS mapping must never redirect that crop to another output.
        let mut monitor = grant.monitor.lock().unwrap();
        if let Some(layout) = &grant.workspace {
            return !self
                .devices
                .iter()
                .filter(|d| d.has_capability(Cap::PointerAbsolute))
                .flat_map(|d| d.regions())
                .any(|r| {
                    same_output(layout.output.rect, r)
                        && coordinates(&monitor, r, [0., 0.]).is_some()
                });
        }
        let Some(r) = self
            .devices
            .iter()
            .filter(|d| d.has_capability(Cap::PointerAbsolute))
            .flat_map(|d| d.regions())
            .find(|r| r.mapping_id.is_some() && r.mapping_id == monitor.mapping)
        else {
            return false;
        };
        let rect = [r.x as i32, r.y as i32, r.width as i32, r.height as i32];
        let changed = rect != monitor.rect
            && rect[2] > 0
            && rect[3] > 0
            && rect.iter().all(|v| v.unsigned_abs() <= 1_000_000);
        if changed {
            monitor.rect = rect;
        }
        changed
    }
    fn frame(&self, d: &Device) -> Result<()> {
        let now = rustix::time::clock_gettime(rustix::time::ClockId::Monotonic);
        d.device().frame(
            self.connection.serial(),
            now.tv_sec as u64 * 1_000_000 + now.tv_nsec as u64 / 1000,
        );
        self.connection.flush()?;
        Ok(())
    }
    fn device(&self, cap: Cap) -> Result<&Device> {
        self.devices
            .iter()
            .find(|d| d.has_capability(cap))
            .context("EIS device unavailable")
    }
    pub fn send(&self, event: Message, grant: &Grant) -> Result<()> {
        let device = match event {
            Message::Key(code, down) => {
                let d = self.device(Cap::Keyboard)?;
                d.interface::<ei::Keyboard>()
                    .context("Keyboard unavailable")?
                    .key(
                        code as u32,
                        if down {
                            ei::keyboard::KeyState::Press
                        } else {
                            ei::keyboard::KeyState::Released
                        },
                    );
                d
            }
            Message::Button(code, down) => {
                let d = self.device(Cap::Button)?;
                d.interface::<ei::Button>()
                    .context("Button unavailable")?
                    .button(
                        code as u32,
                        if down {
                            ei::button::ButtonState::Press
                        } else {
                            ei::button::ButtonState::Released
                        },
                    );
                d
            }
            Message::Scroll(horizontal, n) => {
                let d = self.device(Cap::Scroll)?;
                let delta = n.checked_mul(120).context("Scroll too large")?;
                let (x, y) = if horizontal { (delta, 0) } else { (0, delta) };
                d.interface::<ei::Scroll>()
                    .context("Scroll unavailable")?
                    .scroll_discrete(x, y);
                d
            }
            Message::Motion(x, y) => {
                let monitor = grant.monitor.lock().unwrap();
                let (d, [x, y]) = self
                    .devices
                    .iter()
                    .filter(|d| d.has_capability(Cap::PointerAbsolute))
                    .find_map(|d| {
                        d.regions().iter().find_map(|r| {
                            coordinates(&monitor, r, [x as f32, y as f32]).map(|at| (d, at))
                        })
                    })
                    .context("Unmapped EIS monitor")?;
                d.interface::<ei::PointerAbsolute>()
                    .context("Pointer unavailable")?
                    .motion_absolute(x, y);
                d
            }
            Message::Symbol(..) => bail!("Key not in compositor layout"),
        };
        self.frame(device)
    }
}
fn same_output([x, y, w, h]: [i32; 4], r: &Region) -> bool {
    [x, y] == [r.x as i32, r.y as i32]
        && w.abs_diff(r.width as i32) <= 2
        && h.abs_diff(r.height as i32) <= 2
}
fn coordinates(m: &othersky_portal::Monitor, r: &Region, local: [f32; 2]) -> Option<[f32; 2]> {
    let [_, _, w, h] = m.rect;
    let same = match (&m.mapping, &r.mapping_id) {
        (Some(a), Some(b)) => a == b,
        _ => same_output(m.rect, r),
    };
    (same && r.width > 0 && r.height > 0).then(|| {
        [
            r.x as f32 + local[0] * r.width as f32 / w as f32,
            r.y as f32 + local[1] * r.height as f32 / h as f32,
        ]
    })
}
#[test]
fn matched_regions() {
    let m = othersky_portal::Monitor {
        node: 2,
        id: "left".into(),
        mapping: Some("a".into()),
        rect: [-900, 0, 900, 600],
    };
    let mut r = Region {
        x: 0,
        y: 50,
        width: 1800,
        height: 1200,
        scale: 1.,
        mapping_id: Some("a".into()),
    };
    assert_eq!(coordinates(&m, &r, [10., 20.]), Some([20., 90.]));
    r.mapping_id = Some("b".into());
    assert_eq!(coordinates(&m, &r, [10., 20.]), None);
}

#[test]
fn active_layout_and_locks() -> Result<()> {
    let ctx = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
    let keymap = xkb::Keymap::new_from_names(
        &ctx,
        "",
        "pc105",
        "us,de",
        "",
        None,
        xkb::KEYMAP_COMPILE_NO_FLAGS,
    )
    .context("Test layouts")?;
    let source = keymap.get_as_string(xkb::KEYMAP_FORMAT_TEXT_V1);
    let us = map(source.clone(), 0, 0)?;
    let de = map(source.clone(), 1, 0)?;
    assert_eq!(us[&'y'].code, de[&'z'].code);
    assert!(!us.contains_key(&'€'));
    assert!(de[&'€'].level3);
    assert!(!de.contains_key(&'🌙'));
    let caps = map(source, 0, 1 << keymap.mod_get_index(xkb::MOD_NAME_CAPS))?;
    assert!(!caps[&'A'].shift);
    assert!(caps[&'a'].shift);
    Ok(())
}
