//! Session-local evdev reader. Never keep the text or codes of ordinary keys.
use crate::Person;
use std::{
    collections::HashMap,
    fs::{self, File},
    os::{
        fd::AsRawFd,
        unix::fs::{MetadataExt, OpenOptionsExt},
    },
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

pub enum Key {
    Tab,
    Escape(u32),
}

#[derive(Default)]
struct Input {
    person: Person,
    presses: Vec<Key>,
    left: Option<Instant>,
    /// When a finger came down on a touchpad or screen.
    touch: Option<Instant>,
}

impl Input {
    fn event(&mut self, kind: u16, code: u16, value: i32, at: Instant, millis: u32) {
        let newer = |old: &mut Option<Instant>| *old = Some(old.map_or(at, |t| t.max(at)));
        match (kind, code, value) {
            (2, _, _) | (3, 0 | 1 | 53 | 54, _) => newer(&mut self.person.moved),
            (1, 0x110..=0x117 | 0x14a, 1) => {
                newer(&mut self.person.moved);
                newer(&mut self.person.acted);
                match code {
                    // Left-handed people swap the two, and only the desktop knows.
                    0x110 | 0x111 => newer(&mut self.left),
                    0x14a => self.touch = Some(at),
                    _ => {}
                }
            }
            // Tapping to click has no button here. The desktop makes the click when the finger lifts.
            (1, 0x14a, 0) => {
                if self
                    .touch
                    .take()
                    .is_some_and(|t| at.saturating_duration_since(t) < TAP)
                {
                    newer(&mut self.left);
                }
            }
            (1, _, 1) => {
                newer(&mut self.person.acted);
                let key = match code {
                    1 => Key::Escape(millis),
                    15 => Key::Tab,
                    _ => return,
                };
                if self.presses.len() < 64 {
                    self.presses.push(key);
                }
            }
            _ => {}
        }
    }
}

pub struct Physical {
    files: HashMap<PathBuf, Device>,
    scan: Instant,
    input: Input,
}

/// Longer than any desktop still takes for a tap.
const TAP: Duration = Duration::from_millis(300);

/// Bluetooth Low Energy mice and keyboards come through the kernel's uhid, which is virtual too.
fn hardware(path: &Path) -> bool {
    path.starts_with("/sys/devices")
        && (!path.starts_with("/sys/devices/virtual")
            || path.starts_with("/sys/devices/virtual/misc/uhid"))
}

struct Device {
    file: File,
    #[cfg(debug_assertions)]
    mouse_only: bool,
}

#[cfg(debug_assertions)]
fn test_mouse(name: &str, pretend: bool, enabled: bool) -> bool {
    pretend && enabled && name.trim_end_matches('\n') == "othersky-test-mouse"
}

#[cfg(debug_assertions)]
fn mouse_event(kind: u16, code: u16) -> bool {
    matches!((kind, code), (1, 0x110..=0x117) | (2, _) | (3, 0 | 1))
}

fn device(path: &Path) -> Option<Device> {
    let file = File::options()
        .read(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW)
        .open(path)
        .ok()?;
    // Check the opened node, even if eventN was recycled during hotplug.
    let dev = file.metadata().ok()?.rdev();
    let sys = fs::canonicalize(format!(
        "/sys/dev/char/{}:{}",
        libc::major(dev),
        libc::minor(dev)
    ))
    .ok()?;
    if sys.file_name() != path.file_name() {
        return None;
    }
    if !hardware(&sys) {
        #[cfg(debug_assertions)]
        if !sys.starts_with("/sys/devices/virtual/input")
            || !test_mouse(
                &fs::read_to_string(sys.parent()?.join("name")).ok()?,
                std::env::var_os("OTHERSKY_PRETEND").is_some_and(|s| !s.is_empty()),
                std::env::var("OTHERSKY_TEST_MOUSE").as_deref() == Ok("1"),
            )
        {
            return None;
        }
        #[cfg(not(debug_assertions))]
        return None;
    }
    // EVIOCSCLOCKID. Use the same clock as Instant, even across wall clock changes.
    let clock = libc::CLOCK_MONOTONIC;
    let ok = unsafe { libc::ioctl(file.as_raw_fd(), 0x400445a0, &clock) };
    (ok == 0).then_some(Device {
        file,
        #[cfg(debug_assertions)]
        mouse_only: !hardware(&sys),
    })
}

impl Physical {
    pub fn open() -> Option<Self> {
        let mut reader = Self {
            files: HashMap::new(),
            scan: Instant::now(),
            input: Input::default(),
        };
        reader.poll();
        (!reader.files.is_empty()).then_some(reader)
    }

    fn poll(&mut self) {
        if Instant::now() >= self.scan {
            self.scan = Instant::now() + Duration::from_secs(1);
            if let Ok(entries) = fs::read_dir("/dev/input") {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if entry.file_name().as_encoded_bytes().starts_with(b"event")
                        && !self.files.contains_key(&path)
                        && let Some(file) = device(&path)
                    {
                        #[cfg(debug_assertions)]
                        if file.mouse_only && self.files.values().any(|d| d.mouse_only) {
                            continue;
                        }
                        self.files.insert(path, file);
                    }
                }
            }
        }
        self.files.retain(|_, file| drain(file, &mut self.input));
    }

    pub fn person(&mut self) -> Person {
        self.poll();
        self.input.person
    }

    pub fn presses(&mut self) -> Vec<Key> {
        self.poll();
        std::mem::take(&mut self.input.presses)
    }

    pub fn take_left(&mut self) -> Option<Instant> {
        self.poll();
        self.input.left.take()
    }
}

fn drain(device: &Device, input: &mut Input) -> bool {
    let mut events = [unsafe { std::mem::zeroed::<libc::input_event>() }; 32];
    loop {
        // evdev always returns a whole number of input_event records.
        let n = unsafe {
            libc::read(
                device.file.as_raw_fd(),
                events.as_mut_ptr().cast(),
                size_of_val(&events),
            )
        };
        if n < 0 {
            return std::io::Error::last_os_error().kind() == std::io::ErrorKind::WouldBlock;
        }
        if n == 0 {
            return false;
        }
        let now = Instant::now();
        let mut clock = libc::timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        if unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut clock) } != 0 {
            return false;
        }
        let sample = Duration::new(clock.tv_sec as u64, clock.tv_nsec as u32);
        for e in &events[..n as usize / size_of::<libc::input_event>()] {
            #[cfg(debug_assertions)]
            if device.mouse_only && !mouse_event(e.type_, e.code) {
                continue;
            }
            let when = Duration::new(e.time.tv_sec as u64, e.time.tv_usec as u32 * 1000);
            if let Some(at) = now.checked_sub(sample.saturating_sub(when)) {
                input.event(e.type_, e.code, e.value, at, when.as_millis() as u32);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(debug_assertions)]
    #[test]
    fn pretend_mouse_needs_both_switches_and_cannot_send_keys() {
        let name = "othersky-test-mouse";
        assert!(test_mouse(name, true, true));
        assert!(!test_mouse(name, false, true));
        assert!(!test_mouse(name, true, false));
        assert!(!test_mouse("another-mouse", true, true));
        assert!(!mouse_event(1, 15));
        assert!(!mouse_event(1, 1));
        assert!(!mouse_event(1, 30));
        assert!(mouse_event(1, 0x110));
        assert!(mouse_event(2, 0));
    }

    #[test]
    fn buffered_button_is_not_retimed_on_read_or_replayed_after_unplug() {
        use std::{
            io::Write,
            os::{fd::OwnedFd, unix::net::UnixStream},
        };
        let (rx, mut tx) = UnixStream::pair().unwrap();
        rx.set_nonblocking(true).unwrap();
        let dev = Device {
            file: File::from(OwnedFd::from(rx)),
            #[cfg(debug_assertions)]
            mouse_only: false,
        };
        let mut clock = libc::timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        assert_eq!(
            unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut clock) },
            0
        );
        let mut record = (clock.tv_sec - 3).to_ne_bytes().to_vec();
        record.extend((clock.tv_nsec / 1000).to_ne_bytes());
        record.extend(1u16.to_ne_bytes());
        record.extend(0x110u16.to_ne_bytes());
        record.extend(1i32.to_ne_bytes());
        assert_eq!(record.len(), size_of::<libc::input_event>());
        tx.write_all(&record).unwrap();
        let mut input = Input::default();
        assert!(drain(&dev, &mut input));
        let press = input.left.take().unwrap();
        assert!(press.elapsed() >= Duration::from_secs(3));
        assert_eq!(input.person.moved, Some(press));
        assert_eq!(input.person.acted, Some(press));
        drop(tx);
        assert!(!drain(&dev, &mut input));
        assert!(input.left.is_none());
    }

    #[test]
    fn only_hardware() {
        assert!(hardware(Path::new(
            "/sys/devices/pci0000:00/usb1/input/event7"
        )));
        assert!(!hardware(Path::new(
            "/sys/devices/virtual/input/input9/event7"
        )));
        assert!(hardware(Path::new(
            "/sys/devices/virtual/misc/uhid/0005:046D:B023.0004/input/input31/event12"
        )));
        assert!(!hardware(Path::new("/tmp/event7")));
    }

    #[test]
    fn either_main_button_can_be_the_left_one() {
        for (code, counts) in [(0x110, true), (0x111, true), (0x112, false)] {
            let mut input = Input::default();
            input.event(1, code, 1, Instant::now(), 0);
            assert_eq!(input.left.is_some(), counts);
        }
    }

    #[test]
    fn a_short_tap_can_be_a_click_and_a_stroke_cannot() {
        let mut input = Input::default();
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        input.event(1, 0x14a, 1, at(0), 0);
        assert_eq!(input.left, None);
        input.event(1, 0x14a, 0, at(90), 90);
        assert_eq!(input.left.take(), Some(at(90)));
        input.event(1, 0x14a, 1, at(1000), 1000);
        input.event(1, 0x14a, 0, at(1900), 1900);
        assert_eq!(input.left, None);
    }

    #[test]
    fn recorded_events_keep_their_times_across_devices_and_ignore_repeats() {
        let mut input = Input::default();
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        for (ms, kind, code, value) in [
            (10, 1, 15, 1),
            (11, 1, 15, 2),
            (12, 1, 15, 0),
            (15, 1, 1, 1),
            (16, 1, 1, 2),
            (17, 1, 1, 0),
            (19, 1, 30, 1),
            (18, 1, 0x110, 1),
            (20, 2, 0, -1),
        ] {
            input.event(kind, code, value, at(ms), ms as u32);
        }
        assert!(matches!(input.presses[..], [Key::Tab, Key::Escape(15)]));
        assert_eq!(input.person.acted, Some(at(19)));
        assert_eq!(input.person.moved, Some(at(20)));
        assert_eq!(input.left, Some(at(18)));
    }
}
