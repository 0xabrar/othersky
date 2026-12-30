//! X11 lets us grab keys ourselves, and says at once whether we got them.
use crate::{Answer, Tell, chord::*, used_here};
use anyhow::{Context, Result, ensure};
use std::{
    collections::HashSet,
    process::Command,
    sync::{Arc, Mutex},
    thread,
};
use x11rb::{
    connection::Connection,
    protocol::{Event, xinput as xi, xproto::*},
    rust_connection::RustConnection,
};

type Chord = (u8, u16);
/// Caps Lock and Num Lock are modifiers too, and make no difference.
const LOCKS: [u16; 4] = [0, 2, 16, 18];

/// What each key types without Shift, by its code.
pub fn key_names(c: &RustConnection) -> Result<Vec<String>> {
    let (min, max) = (c.setup().min_keycode, c.setup().max_keycode);
    let map = c.get_keyboard_mapping(min, max - min + 1)?.reply()?;
    let mut names = vec![String::new(); min as usize];
    names.extend(
        map.keysyms
            .chunks_exact(map.keysyms_per_keycode as usize)
            .map(|row| name(row[0])),
    );
    Ok(names)
}
/// The keyboards and mice a person can touch.
pub fn real_devices(c: &RustConnection) -> HashSet<u16> {
    let mut ids = HashSet::new();
    if let Some(devices) = xi::xi_query_device(c, 0u16)
        .ok()
        .and_then(|c| c.reply().ok())
    {
        for d in devices.infos {
            if matches!(
                d.type_,
                xi::DeviceType::SLAVE_KEYBOARD | xi::DeviceType::SLAVE_POINTER
            ) && d.enabled
                && !d.name.windows(5).any(|s| s == b"XTEST")
            {
                ids.insert(d.deviceid);
            }
        }
    }
    ids
}

pub(crate) struct Grabs {
    conn: Arc<RustConnection>,
    root: u32,
    names: Vec<String>,
    bindings: Arc<Mutex<[Option<Chord>; 2]>>,
}
impl Grabs {
    pub fn open(tell: Tell) -> Result<Self> {
        let (c, n) = x11rb::connect(None)?;
        let root = c.setup().roots[n].root;
        let names = key_names(&c)?;
        // Pair the raw press with the grabbed key on the same ordered connection.
        // Another connection can be a few events ahead or behind.
        xi::xi_query_version(&c, 2, 1)?.reply()?;
        xi::xi_select_events(
            &c,
            root,
            &[
                xi::EventMask {
                    deviceid: xi::Device::ALL_MASTER.into(),
                    mask: vec![xi::XIEventMask::RAW_KEY_PRESS],
                },
                xi::EventMask {
                    deviceid: xi::Device::ALL.into(),
                    mask: vec![xi::XIEventMask::HIERARCHY],
                },
            ],
        )?
        .check()?;
        let conn = Arc::new(c);
        let bindings = Arc::new(Mutex::new([None; 2]));
        let (events, bound) = (conn.clone(), bindings.clone());
        thread::spawn(move || listen(&events, &bound, &tell));
        Ok(Self {
            conn,
            root,
            names,
            bindings,
        })
    }
    fn unbind(&self, (code, mask): Chord) {
        for extra in LOCKS {
            if let Ok(c) = self.conn.ungrab_key(code, self.root, (mask | extra).into()) {
                let _ = c.check();
            }
        }
    }
    /// When these keys are refused, the old ones go on working.
    pub fn bind(&self, slot: usize, shortcut: &str) -> Result<()> {
        let now = *self.bindings.lock().unwrap();
        let next = if shortcut.is_empty() {
            None
        } else {
            let (mask, k) = parse_shortcut(shortcut)?;
            ensure!(authorized(mask, k), "Add Ctrl, Alt or Super");
            let code = self
                .names
                .iter()
                .position(|v| v == k)
                .context("Key not available")? as u8;
            let next = Some((code, mask));
            if now[slot] == next {
                return Ok(());
            }
            ensure!(now[1 - slot] != next, used_here(1 - slot));
            for extra in LOCKS {
                if self
                    .conn
                    .grab_key(
                        false,
                        self.root,
                        (mask | extra).into(),
                        code,
                        GrabMode::ASYNC,
                        GrabMode::ASYNC,
                    )?
                    .check()
                    .is_err()
                {
                    self.unbind((code, mask));
                    anyhow::bail!(
                        "Used by {}. Try another letter",
                        owner(mask, k).unwrap_or_else(|| "another app".into())
                    )
                }
            }
            next
        };
        if let Some(old) = now[slot] {
            self.unbind(old)
        }
        self.bindings.lock().unwrap()[slot] = next;
        Ok(())
    }
}

/// X11 repeats a held key as a release and a press at the same instant. A server inside another
/// one, or a busy remote one, puts a few milliseconds between them. No finger is that quick.
pub fn repeats(released: Option<(u8, u32)>, (code, time): (u8, u32)) -> bool {
    released.is_some_and(|(key, at)| key == code && time.wrapping_sub(at) <= 30)
}

fn listen(conn: &RustConnection, bindings: &Mutex<[Option<Chord>; 2]>, tell: &Tell) {
    let mut devices = real_devices(conn);
    let mut proof = Press::default();
    let mut released = None;
    while let Ok(event) = conn.wait_for_event() {
        match event {
            Event::XinputHierarchy(_) => devices = real_devices(conn),
            Event::XinputRawKeyPress(k) => proof.observe(
                k.detail,
                k.time,
                devices.contains(&k.sourceid) && !k.flags.contains(xi::KeyEventFlags::KEY_REPEAT),
            ),
            Event::KeyRelease(k) => released = Some((k.detail, k.time)),
            Event::KeyPress(k) if repeats(released.take(), (k.detail, k.time)) => {}
            Event::KeyPress(k) => {
                let real =
                    proof.consume(k.detail.into(), k.time) && k.response_type == KEY_PRESS_EVENT;
                let chord = Some((k.detail, u16::from(k.state) & 77));
                let which = bindings.lock().unwrap().iter().position(|c| *c == chord);
                if let Some(which) = which {
                    tell(Answer::Pressed { which, real })
                }
            }
            _ => {}
        }
    }
}

/// The last press of a real key, until a grabbed key claims it.
#[derive(Default)]
struct Press(Option<(u32, u32)>);
impl Press {
    fn observe(&mut self, code: u32, time: u32, real: bool) {
        self.0 = real.then_some((code, time));
    }
    fn consume(&mut self, code: u32, time: u32) -> bool {
        self.0.take() == Some((code, time))
    }
}

/// The app that has these keys, where the desktop tells.
fn owner(mask: u16, key: &str) -> Option<String> {
    let output = Command::new("xfconf-query")
        .args(["-c", "xfce4-keyboard-shortcuts", "-lv"])
        .output()
        .ok()?;
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        let Some((path, cmd)) = line.split_once(char::is_whitespace) else {
            continue;
        };
        let Some(combo) = path.strip_prefix("/commands/custom/") else {
            continue;
        };
        let mut bits = 0;
        let mut letter = "";
        for token in combo.split(['<', '>', '+']) {
            match token.to_ascii_lowercase().as_str() {
                "primary" | "control" | "ctrl" => bits |= 4,
                "alt" | "mod1" => bits |= 8,
                "shift" => bits |= 1,
                "super" | "mod4" => bits |= 64,
                "" => {}
                _ => letter = token,
            }
        }
        if bits == mask && letter.eq_ignore_ascii_case(key) {
            let cmd = cmd.split_whitespace().next()?.rsplit('/').next()?;
            return Some(match cmd {
                "stt-toggle" | "whisper-toggle" | "stt-toggle-indicator" => "dictation".into(),
                "sh" | "bash" | "env" => "another app".into(),
                _ => cmd.replace('-', " "),
            });
        }
    }
    None
}

#[test]
fn a_held_key_is_one_press() {
    assert!(repeats(Some((38, 5000)), (38, 5000)));
    assert!(repeats(Some((38, 5000)), (38, 5012)));
    assert!(repeats(Some((38, u32::MAX)), (38, 3)));
    // A quick second press, another key, and the first press of all.
    assert!(!repeats(Some((38, 5000)), (38, 5060)));
    assert!(!repeats(Some((37, 5000)), (38, 5000)));
    assert!(!repeats(None, (38, 5000)));
}

#[cfg(test)]
#[test]
fn unmute_requires_a_matching_physical_press() {
    let mut proof = Press::default();
    proof.observe(54, 100, true);
    assert!(!proof.consume(55, 100));
    proof.observe(54, 100, true);
    assert!(!proof.consume(54, 101));
    proof.observe(54, 100, true);
    proof.observe(54, 100, false);
    assert!(!proof.consume(54, 100));
    proof.observe(54, 101, true);
    assert!(proof.consume(54, 101));
    assert!(!proof.consume(54, 101));
}
