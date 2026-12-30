//! Compositor-owned shortcuts. Recommit the same object so a refused change
//! leaves the previous binding active.
use super::{Pair, Report, Route, State, chord::parse_shortcut};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
    thread,
};
use wayland_client::{
    Connection, Dispatch, QueueHandle, WEnum,
    globals::{GlobalListContents, registry_queue_init},
    protocol::wl_registry,
};
use xkeysym::{Keysym, key};

mod protocol {
    use wayland_client::{self, protocol::wl_seat};
    mod __interfaces {
        use wayland_client::protocol::__interfaces::{WL_SEAT_INTERFACE, wl_seat_interface};
        wayland_scanner::generate_interfaces!("src/xx-hotkey-v1.xml");
    }
    use __interfaces::*;
    wayland_scanner::generate_client_code!("src/xx-hotkey-v1.xml");
}
use protocol::{
    xx_hotkey_manager_v1::{Modifiers, XxHotkeyManagerV1 as Manager},
    xx_hotkey_v1::{DenyReason, Event, XxHotkeyV1 as Hotkey},
};

pub(super) fn trigger(keys: &str) -> Option<(u32, Modifiers)> {
    let (mask, k) = parse_shortcut(keys).ok()?;
    let sym = match k {
        "Enter" => key::Return,
        "Escape" => key::Escape,
        "Space" => key::space,
        "Tab" => key::Tab,
        "Backspace" => key::BackSpace,
        "Delete" => key::Delete,
        "PageUp" => key::Prior,
        "PageDown" => key::Next,
        "Home" => key::Home,
        "End" => key::End,
        "Insert" => key::Insert,
        "Left" => key::Left,
        "Right" => key::Right,
        "Up" => key::Up,
        "Down" => key::Down,
        "Plus" => key::plus,
        _ if k.len() == 1 && !k.as_bytes()[0].is_ascii_control() => {
            Keysym::from_char(k.chars().next()?.to_ascii_lowercase()).raw()
        }
        _ => {
            key::F1
                + k.strip_prefix('F')?
                    .parse::<u32>()
                    .ok()
                    .filter(|n| (1..=24).contains(n))?
                - 1
        }
    };
    let mut mods = Modifiers::empty();
    for (bit, flag) in [
        (4, Modifiers::Ctrl),
        (8, Modifiers::Alt),
        (64, Modifiers::Super),
        (1, Modifiers::Shift),
    ] {
        if mask & bit != 0 {
            mods |= flag
        }
    }
    Some((sym, mods))
}

#[derive(Default)]
struct Binding {
    object: Option<Hotkey>,
    bound: String,
    pending: VecDeque<String>,
    state: State,
}
#[derive(Default)]
struct Bindings {
    slots: [Binding; 2],
    report: Option<Report>,
}
impl Bindings {
    fn show(&self) {
        if let Some(report) = &self.report {
            report.states(self.slots.each_ref().map(|slot| slot.state.clone()));
        }
    }
    fn disconnected(&mut self) {
        for slot in &mut self.slots {
            if slot.object.is_some() {
                slot.state = State::Failed("Lost connection to the desktop.".into())
            }
        }
        self.show()
    }
}
#[derive(Clone, Default)]
struct Listener(Arc<Mutex<Bindings>>);
wayland_client::delegate_noop!(Listener: ignore Manager);
impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Listener {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
impl Dispatch<Hotkey, usize> for Listener {
    fn event(
        s: &mut Self,
        object: &Hotkey,
        event: Event,
        &i: &usize,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let mut bindings = s.0.lock().unwrap();
        let slot = &mut bindings.slots[i];
        if slot.object.as_ref() != Some(object) {
            return;
        }
        match event {
            Event::Bound => {
                let Some(name) = slot.pending.pop_front() else {
                    return;
                };
                slot.bound = name;
                if !slot.pending.is_empty() {
                    return;
                }
                slot.state = State::Set(slot.bound.clone());
            }
            Event::Denied { reason, .. } => {
                slot.pending.pop_front();
                if !slot.pending.is_empty() {
                    return;
                }
                slot.state = if reason == WEnum::Value(DenyReason::AlreadyBound) {
                    State::Taken
                } else {
                    State::Failed("The desktop refused these keys.".into())
                };
            }
            Event::Revoked { .. } => {
                object.destroy();
                *slot = Binding {
                    state: State::Failed("The desktop removed this shortcut.".into()),
                    ..Default::default()
                };
            }
            Event::Triggered { .. } => {
                if let Some(report) = &bindings.report {
                    report.pressed(i)
                }
                return;
            }
            _ => return,
        }
        bindings.show()
    }
}

struct Direct {
    manager: Manager,
    conn: Connection,
    queue: QueueHandle<Listener>,
    listener: Listener,
}
impl Route for Direct {
    fn set(&mut self, keys: &Pair, report: Report) {
        let mut bindings = self.listener.0.lock().unwrap();
        bindings.report = Some(report);
        for (i, (slot, name)) in bindings.slots.iter_mut().zip(keys).enumerate() {
            if name.is_empty() {
                if let Some(object) = slot.object.take() {
                    object.destroy()
                }
                *slot = Binding::default();
            } else if slot.pending.is_empty() && name == &slot.bound {
                slot.state = State::Set(name.clone());
            } else if let Some((sym, mods)) = trigger(name) {
                if slot.pending.back() == Some(name) {
                    continue;
                }
                let object = slot.object.get_or_insert_with(|| {
                    let h = self.manager.create_hotkey(&self.queue, i);
                    h.set_description(
                        ["Turn Othersky on or off", "Mute or unmute Othersky"][i].into(),
                    );
                    h
                });
                slot.state = State::Waiting;
                slot.pending.push_back(name.clone());
                object.set_key_trigger(sym, mods);
                object.commit();
            } else {
                slot.state = State::Failed("Try different keys.".into());
            }
        }
        if self.conn.flush().is_err() {
            bindings.disconnected()
        } else {
            bindings.show()
        }
    }
}

pub fn open() -> Option<Box<dyn Route>> {
    let conn = Connection::connect_to_env().ok()?;
    let (globals, mut queue) = registry_queue_init::<Listener>(&conn).ok()?;
    let handle = queue.handle();
    let manager = globals.bind::<Manager, _, _>(&handle, 1..=1, ()).ok()?;
    manager.set_app_id(othersky_core::APP_ID.into());
    let mut listener = Listener::default();
    let route = Direct {
        manager,
        conn,
        queue: handle,
        listener: listener.clone(),
    };
    thread::spawn(move || {
        while queue.blocking_dispatch(&mut listener).is_ok() {}
        listener.0.lock().unwrap().disconnected();
    });
    Some(Box::new(route))
}
#[test]
fn unshifted_key_and_protocol_bits() {
    assert_eq!(
        trigger("Ctrl+Alt+Shift+Super+M"),
        Some((key::m, Modifiers::all()))
    );
    assert_eq!(trigger("F8"), Some((key::F8, Modifiers::empty())));
    assert_eq!(trigger("Ctrl+PageUp"), Some((key::Prior, Modifiers::Ctrl)));
    assert_eq!(trigger("Alt+F99"), None);
}

#[test]
#[ignore = "private compositor with xx-hotkey-v1"]
fn compositor_binds_and_releases() {
    use super::{Answer, Ask, listen};
    use std::{sync::mpsc, time::Duration};
    let (tx, rx) = mpsc::channel();
    let tell = std::sync::Arc::new(move |answer| drop(tx.send(answer)));
    let commands = listen(tell, othersky_desktops::Quirks::current());
    let ask = |name: &str| {
        let keys = [name.to_owned(), String::new()];
        commands.send(Ask::Set(keys.clone())).unwrap();
        loop {
            if let Answer::States(pair, states) = rx.recv_timeout(Duration::from_secs(3)).unwrap()
                && pair == keys
                && states[0] != State::Waiting
            {
                return states[0].clone();
            }
        }
    };
    assert_eq!(ask("Ctrl+Alt+F8"), State::Set("Ctrl+Alt+F8".into()));
    assert_eq!(ask("Ctrl+Alt+F7"), State::Set("Ctrl+Alt+F7".into()));
    assert_eq!(ask(""), State::NotSet);
}
