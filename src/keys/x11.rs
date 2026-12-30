//! The keyboard, the mouse and the windows on X11, as the person uses them.
use super::physical;
use crate::{Bus, Msg};
use anyhow::{Result, ensure};
use othersky_shortcuts::{key_names, repeats};
use std::sync::Arc;
use x11rb::{
    connection::Connection,
    protocol::{
        Event,
        randr::{self, ConnectionExt as _},
        xproto::*,
    },
    rust_connection::RustConnection,
};

pub struct X11 {
    pub conn: Arc<RustConnection>,
    pub root: u32,
    names: Vec<String>,
    pub watch: physical::Watch,
}
impl X11 {
    pub fn new(bus: Bus) -> Result<Self> {
        let (c, n) = x11rb::connect(None)?;
        let root = c.setup().roots[n].root;
        let names = key_names(&c)?;
        let watch = physical::Watch::default();
        // X11 can omit raw releases on the connection that grabbed the shortcut.
        // Observe from a separate, ungrabbed client so no modifier stays latched.
        let (observer, _) = x11rb::connect(None)?;
        let mut physical = physical::Physical::open(&observer, root, &names, watch.clone())?;
        let input = bus.clone();
        std::thread::spawn(move || {
            while let Ok(event) = observer.wait_for_event() {
                physical.observe(&event, &observer, &input);
            }
        });
        c.change_window_attributes(
            root,
            &ChangeWindowAttributesAux::new()
                .event_mask(EventMask::SUBSTRUCTURE_NOTIFY | EventMask::PROPERTY_CHANGE),
        )?
        .check()?;
        c.randr_select_input(
            root,
            randr::NotifyMask::SCREEN_CHANGE | randr::NotifyMask::CRTC_CHANGE,
        )?
        .check()?;
        let conn = Arc::new(c);
        let events = conn.clone();
        let active = conn
            .intern_atom(false, b"_NET_ACTIVE_WINDOW")?
            .reply()?
            .atom;
        let keys = names.clone();
        std::thread::spawn(move || {
            let mut sky = None;
            let mut panel = None;
            let mut released = None;
            while let Ok(event) = events.wait_for_event() {
                let (e, down) = match event {
                    Event::MapNotify(m) if m.override_redirect => {
                        let title = events
                            .get_property(false, m.window, AtomEnum::WM_NAME, AtomEnum::ANY, 0, 32)
                            .ok()
                            .and_then(|cookie| cookie.reply().ok());
                        if let Some(t) = title {
                            match t.value.as_slice() {
                                b"Othersky sky" => sky = Some(m.window),
                                b"Othersky settings" => {
                                    panel = Some(m.window);
                                    let _ = events.change_window_attributes(
                                        m.window,
                                        &ChangeWindowAttributesAux::new()
                                            .event_mask(EventMask::FOCUS_CHANGE),
                                    );
                                    let _ = events.flush();
                                }
                                _ => {}
                            }
                        }
                        continue;
                    }
                    Event::FocusOut(f)
                        if Some(f.event) == panel
                            && matches!(f.mode, NotifyMode::NORMAL | NotifyMode::WHILE_GRABBED) =>
                    {
                        let _ = bus.send(Msg::Blur);
                        continue;
                    }
                    Event::PropertyNotify(v) if v.atom == active && sky.is_some() => {
                        for window in [sky, panel].into_iter().flatten() {
                            let _ = events.configure_window(
                                window,
                                &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE),
                            );
                        }
                        let _ = events.flush();
                        continue;
                    }
                    Event::RandrScreenChangeNotify(_) | Event::RandrNotify(_) => {
                        let _ = bus.send(Msg::Screens);
                        continue;
                    }
                    Event::KeyPress(k) if repeats(released.take(), (k.detail, k.time)) => continue,
                    Event::KeyPress(k) => (k, true),
                    Event::KeyRelease(k) => {
                        released = Some((k.detail, k.time));
                        (k, false)
                    }
                    _ => continue,
                };
                let key = keys.get(e.detail as usize).cloned().unwrap_or_default();
                let state = u16::from(e.state) & 77;
                if bus.send(Msg::Pressed(key, state, down)).is_err() {
                    break;
                }
            }
        });
        Ok(Self {
            conn,
            root,
            names,
            watch,
        })
    }
    pub fn focus(&self) -> Option<u32> {
        self.conn
            .get_input_focus()
            .ok()?
            .reply()
            .ok()
            .map(|f| f.focus)
    }
    pub fn is_panel(&self, id: u32) -> bool {
        self.conn
            .get_property(false, id, AtomEnum::WM_NAME, AtomEnum::ANY, 0, 32)
            .ok()
            .and_then(|r| r.reply().ok())
            .is_some_and(|t| t.value == b"Othersky settings")
    }
    pub fn restore(&self, id: u32) {
        if id > 1
            && let Ok(cookie) = self
                .conn
                .set_input_focus(InputFocus::POINTER_ROOT, id, 0u32)
        {
            let _ = cookie.check();
        }
    }
    pub fn record(&self, on: bool) -> Result<()> {
        if on {
            ensure!(
                self.conn
                    .grab_keyboard(false, self.root, 0u32, GrabMode::ASYNC, GrabMode::ASYNC)?
                    .reply()?
                    .status
                    == GrabStatus::SUCCESS,
                "Keyboard busy"
            )
        } else {
            self.conn.ungrab_keyboard(0u32)?.check()?
        }
        Ok(())
    }
    /// While a question is up, Tab and Escape answer it and nothing else. Otherwise the app below
    /// gets them too: Tab moves on in an email, and Escape closes it. The person's own keys are
    /// still seen by the observer, which decides what counts.
    pub fn question(&self, on: bool) {
        for name in ["Tab", "Escape"] {
            let Some(code) = self.names.iter().position(|v| v == name) else {
                continue;
            };
            for extra in [0u16, 2, 16, 18] {
                let (code, extra) = (code as u8, extra.into());
                // Another program may hold one of them. Then it works as it did without this.
                let asked = if on {
                    let mode = GrabMode::ASYNC;
                    self.conn
                        .grab_key(false, self.root, extra, code, mode, mode)
                } else {
                    self.conn.ungrab_key(code, self.root, extra)
                };
                if let Ok(c) = asked {
                    let _ = c.check();
                }
            }
        }
    }
}
