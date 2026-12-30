//! Stop sharing when the session sleeps or locks. Some lockers announce themselves
//! on D-Bus, others only exist as a process for the duration of the lock.
mod hyprland;
use futures_util::StreamExt;
use othersky_desktops::{Quirks, Saver};
use std::{
    fs,
    os::unix::fs::MetadataExt,
    thread,
    time::{Duration, Instant},
};
use tokio::sync::mpsc;
use zbus::{MatchRule, MessageStream, OwnedObjectPath, Proxy, connection::Builder, message::Type};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Away {
    Asleep(bool),
    Locked(bool),
}

#[derive(Clone, Copy)]
enum Event {
    Sleep(bool),
    Request,
    Login(bool),
    Active(bool),
    Saver(bool),
    Program(bool),
    Compositor(bool),
}

#[derive(Default)]
struct Lock {
    login: bool,
    inactive: bool,
    saver: bool,
    program: bool,
    compositor: bool,
    requested: Option<Instant>,
}

impl Lock {
    fn update(&mut self, event: Event, now: Instant) -> bool {
        match event {
            // Lock is a request, not a guarantee that anyone took it.
            Event::Compositor(locked) => self.compositor = locked,
            Event::Active(active) => self.inactive = !active,
            Event::Request => self.requested = Some(now),
            Event::Login(active) | Event::Saver(active) => {
                self.requested = None;
                if matches!(event, Event::Login(_)) {
                    self.login = active;
                } else {
                    self.saver = active;
                }
            }
            Event::Program(active) => {
                if self.program && !active {
                    // swayidle often starts a locker but never sends Unlock.
                    self.requested = None;
                    self.login = false;
                }
                self.program = active;
            }
            Event::Sleep(_) => unreachable!(),
        }
        self.compositor
            || self.inactive
            || self.program
            || self.login
            || self.saver
            || self
                .requested
                .is_some_and(|t| now.duration_since(t) < Duration::from_secs(3))
    }
}

fn locks_while_running(name: &str) -> bool {
    // Nix wrappers run .<name>-wrapped, truncated by Linux to 15 bytes.
    const LOCKERS: &[&str] = &[
        "i3lock",
        "slock",
        "xsecurelock",
        "swaylock",
        "hyprlock",
        "gtklock",
        "waylock",
        "swaylock-effects",
        "wlock",
        "schlock",
        "i3lock-color",
    ];
    LOCKERS.iter().any(|locker| {
        let comm = &locker[..locker.len().min(15)];
        name == comm
            || (name.starts_with('.') && {
                let wrapped = format!(".{locker}-wrapped");
                name == &wrapped[..wrapped.len().min(15)]
            })
    })
}

// A service can start the locker outside our login session, so only the person has to match.
fn locker_running(uid: u32) -> bool {
    let Ok(entries) = fs::read_dir("/proc") else {
        return false;
    };
    entries.flatten().any(|entry| {
        let path = entry.path();
        entry
            .file_name()
            .as_encoded_bytes()
            .iter()
            .all(u8::is_ascii_digit)
            && fs::read_to_string(path.join("comm"))
                .is_ok_and(|s| locks_while_running(s.trim_end()))
            && entry.metadata().is_ok_and(|m| m.uid() == uid)
    })
}

fn locker_window(class: &[u8]) -> bool {
    class.split(|b| *b == 0).any(|part| {
        [
            "light-locker",
            "xscreensaver",
            "xfce4-screensaver",
            "i3lock",
            "slock",
            "xsecurelock",
        ]
        .iter()
        .any(|name| part.eq_ignore_ascii_case(name.as_bytes()))
    })
}

fn locker_visible(c: &x11rb::rust_connection::RustConnection, screen: usize) -> bool {
    use x11rb::{connection::Connection, protocol::xproto::*};
    let root = c.setup().roots[screen].root;
    let Some(tree) = c.query_tree(root).ok().and_then(|r| r.reply().ok()) else {
        return false;
    };
    let classes: Vec<_> = tree
        .children
        .into_iter()
        .filter_map(|w| {
            Some((
                w,
                c.get_property(false, w, AtomEnum::WM_CLASS, AtomEnum::STRING, 0, 64)
                    .ok()?,
            ))
        })
        .collect();
    classes.into_iter().any(|(w, class)| {
        class.reply().is_ok_and(|r| locker_window(&r.value))
            && c.get_window_attributes(w)
                .ok()
                .and_then(|r| r.reply().ok())
                .is_some_and(|a| a.map_state == MapState::VIEWABLE && a.override_redirect)
    })
}

const LOGIN: &str = "org.freedesktop.login1";
const SESSION: &str = "org.freedesktop.login1.Session";
type Sender = mpsc::UnboundedSender<Event>;

async fn display_session(
    bus: &zbus::Connection,
    manager: &Proxy<'_>,
) -> zbus::Result<OwnedObjectPath> {
    let id = std::env::var("XDG_SESSION_ID").unwrap_or_else(|_| "auto".into());
    if let Ok(path) = manager.call("GetSession", &(id.as_str(),)).await {
        return Ok(path);
    }
    // A service under the user manager need not belong to a login session.
    let user: OwnedObjectPath = manager
        .call("GetUser", &(fs::metadata("/proc/self")?.uid(),))
        .await?;
    let user = Proxy::new(bus, LOGIN, user.as_str(), "org.freedesktop.login1.User").await?;
    let (_, path): (String, OwnedObjectPath) = user.get_property("Display").await?;
    Ok(path)
}

async fn delay_sleep(manager: &Proxy<'_>) -> Option<zbus::OwnedFd> {
    manager
        .call(
            "Inhibit",
            &("sleep", "Othersky", "Stop sharing first", "delay"),
        )
        .await
        .ok()
}

async fn system(tx: &Sender) -> zbus::Result<()> {
    let bus = Builder::system()
        .method_timeout(Duration::from_secs(2))
        .build()
        .await?;
    let rule = MatchRule::builder()
        .msg_type(Type::Signal)
        .sender(LOGIN)
        .path_namespace("/org/freedesktop/login1")
        .build()?;
    let mut signals = MessageStream::for_match_rule(rule, &bus, None).await?;
    let manager = Proxy::new(
        &bus,
        LOGIN,
        "/org/freedesktop/login1",
        "org.freedesktop.login1.Manager",
    )
    .await?;
    let mut inhibitor = delay_sleep(&manager).await;
    let path = display_session(&bus, &manager).await.ok();
    if let Some(path) = &path {
        let session = Proxy::new(&bus, LOGIN, path.as_str(), SESSION).await?;
        let active = session.get_property::<bool>("Active").await.unwrap_or(true);
        let _ = tx.send(Event::Active(active));
        if let Ok(locked) = session.get_property::<bool>("LockedHint").await {
            let _ = tx.send(Event::Login(locked));
        }
    } else {
        // Don't keep the inactive flag from a session that no longer exists.
        let _ = tx.send(Event::Active(true));
    }
    while let Some(signal) = signals.next().await {
        let msg = signal?;
        let h = msg.header();
        let interface = h.interface().map(|s| s.as_str());
        let member = h.member().map(|s| s.as_str());
        if interface == Some("org.freedesktop.login1.Manager") && member == Some("PrepareForSleep")
        {
            if let Ok(value) = msg.body().deserialize() {
                let _ = tx.send(Event::Sleep(value));
                if value {
                    // The controller stops sharing asynchronously. Give it a moment
                    // before logind suspends us, without delaying other lock signals.
                    if let Some(fd) = inhibitor.take() {
                        tokio::spawn(async move {
                            tokio::time::sleep(Duration::from_secs(1)).await;
                            drop(fd);
                        });
                    }
                } else {
                    inhibitor = delay_sleep(&manager).await;
                }
            }
            continue;
        }
        let Some(path) = &path else { continue };
        if h.path().map(|p| p.as_str()) != Some(path.as_str()) {
            continue;
        }
        let event = match (interface, member) {
            (Some(SESSION), Some("Lock")) => Event::Request,
            (Some(SESSION), Some("Unlock")) => Event::Login(false),
            (Some("org.freedesktop.DBus.Properties"), Some("PropertiesChanged")) => {
                type Changed = (
                    String,
                    std::collections::HashMap<String, zbus::OwnedVariant>,
                    Vec<String>,
                );
                let Ok((name, mut fields, _)) = msg.body().deserialize::<Changed>() else {
                    continue;
                };
                if name != SESSION {
                    continue;
                }
                if let Some(active) = fields.remove("Active").and_then(|v| bool::try_from(v).ok()) {
                    let _ = tx.send(Event::Active(active));
                }
                if let Some(locked) = fields
                    .remove("LockedHint")
                    .and_then(|v| bool::try_from(v).ok())
                {
                    let _ = tx.send(Event::Login(locked));
                }
                continue;
            }
            _ => continue,
        };
        let _ = tx.send(event);
    }
    Ok(())
}

async fn locked_hint() -> zbus::Result<bool> {
    let bus = Builder::system()
        .method_timeout(Duration::from_secs(2))
        .build()
        .await?;
    let manager = Proxy::new(
        &bus,
        LOGIN,
        "/org/freedesktop/login1",
        "org.freedesktop.login1.Manager",
    )
    .await?;
    let path = display_session(&bus, &manager).await?;
    Proxy::new(&bus, LOGIN, path.as_str(), SESSION)
        .await?
        .get_property("LockedHint")
        .await
}

// `hint` is for a saver that may only blank the screen. When logind is available, system()
// tracks the real lock.
fn saver_event(active: bool, hint: Option<bool>) -> Option<Event> {
    (!active || hint.is_none()).then_some(Event::Saver(active))
}

async fn saver(tx: &Sender, active: bool, means: Saver) {
    let hint = if active && means == Saver::MayOnlyBlank {
        locked_hint().await.ok()
    } else {
        None
    };
    if let Some(event) = saver_event(active, hint) {
        let _ = tx.send(event);
    }
}

async fn desktop(tx: &Sender, means: Saver) -> zbus::Result<()> {
    let bus = Builder::session()
        .method_timeout(Duration::from_secs(2))
        .build()
        .await?;
    let rule = MatchRule::builder()
        .msg_type(Type::Signal)
        .member("ActiveChanged")
        .build()?;
    let mut signals = MessageStream::for_match_rule(rule, &bus, None).await?;
    // Ask only running services. Probing a well-known name can start the screensaver.
    let names = zbus::fdo::DBusProxy::new(&bus).await?.list_names().await?;
    let mut active = false;
    for name in names
        .iter()
        .map(|n| n.as_str())
        .filter(|n| n.ends_with(".ScreenSaver"))
    {
        let path = format!("/{}", name.replace('.', "/"));
        for p in [path.as_str(), "/ScreenSaver"] {
            if let Ok(reply) = bus
                .call_method(Some(name), p, Some(name), "GetActive", &())
                .await
                && let Ok(value) = reply.body().deserialize::<bool>()
            {
                active |= value;
                break;
            }
        }
    }
    saver(tx, active, means).await;
    while let Some(signal) = signals.next().await {
        let msg = signal?;
        if msg
            .header()
            .interface()
            .is_some_and(|i| i.as_str().ends_with(".ScreenSaver"))
            && let Ok(value) = msg.body().deserialize()
        {
            saver(tx, value, means).await;
        }
    }
    Ok(())
}

async fn listen(system_bus: bool, tx: Sender, means: Saver) {
    loop {
        if system_bus {
            let _ = system(&tx).await;
        } else {
            let _ = desktop(&tx, means).await;
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
}

pub fn watch(quirks: &'static Quirks, tell: impl Fn(Away) + Send + 'static) {
    thread::spawn(move || {
        let display = (!othersky_core::Desktop::current().wayland())
            .then(|| x11rb::connect(None).ok())
            .flatten();
        let uid = fs::metadata("/proc/self")
            .map(|m| m.uid())
            .unwrap_or(u32::MAX);
        let mut lock = Lock::default();
        let mut locked = false;
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let (tx, mut rx) = mpsc::unbounded_channel();
                if othersky_core::Desktop::current().wayland() {
                    hyprland::watch(tx.clone());
                }
                tokio::spawn(listen(true, tx.clone(), quirks.saver));
                tokio::spawn(listen(false, tx, quirks.saver));
                let mut poll = tokio::time::interval(Duration::from_millis(350));
                loop {
                    let event = tokio::select! {
                        Some(event) = rx.recv() => event,
                        _ = poll.tick() => Event::Program(locker_running(uid)
                            || display.as_ref().is_some_and(|(c,n)| locker_visible(c,*n))),
                    };
                    if let Event::Sleep(asleep) = event {
                        tell(Away::Asleep(asleep));
                        continue;
                    }
                    let active = lock.update(event, Instant::now());
                    if active != locked {
                        locked = active;
                        tell(Away::Locked(active));
                    }
                }
            })
    });
}

#[cfg(test)]
#[test]
fn silent_lockers_are_distinct_from_grabs_and_idle_daemons() {
    for name in ["i3lock", "slock", "xsecurelock"] {
        assert!(locks_while_running(name));
    }
    for name in [
        "othersky",
        "game",
        "xscreensaver",
        "xfce4-screensaver",
        "light-locker",
    ] {
        assert!(!locks_while_running(name));
    }
    assert!(locker_window(b"xfce4-screensaver\0Xfce4-screensaver\0"));
    assert!(locker_window(b"xscreensaver\0XScreenSaver\0"));
    assert!(locker_window(b"light-locker\0Light-locker\0"));
    assert!(!locker_window(b"menu\0Othersky\0"));
}

#[test]
fn wayland_lockers_include_linux_comm_and_wrapped_names() {
    for name in [
        "swaylock",
        "hyprlock",
        "gtklock",
        "waylock",
        ".swaylock-wrapp",
        ".gtklock-wrappe",
        "swaylock-effect",
    ] {
        assert!(locks_while_running(name), "{name}");
    }
    for name in [
        "swayidle",
        "hypridle",
        "swaylock-helper",
        "waylockd",
        "gtklock.conf",
    ] {
        assert!(!locks_while_running(name), "{name}");
    }
}

#[test]
fn a_request_expires_unless_a_locker_took_it() {
    let mut lock = Lock::default();
    let t = Instant::now();
    let later = t + Duration::from_secs(5);
    assert!(lock.update(Event::Request, t));
    assert!(!lock.update(Event::Program(false), later));
    for event in [Event::Login(true), Event::Saver(true)] {
        let mut lock = Lock::default();
        assert!(lock.update(Event::Request, t));
        assert!(lock.update(event, t));
        assert!(lock.update(Event::Program(false), later));
    }
}

#[test]
fn the_running_locker_wins_over_unlock_and_its_exit_clears_a_request() {
    let mut lock = Lock::default();
    let t = Instant::now();
    for event in [
        Event::Request,
        Event::Program(true),
        Event::Login(false),
        Event::Saver(false),
        Event::Request,
    ] {
        assert!(lock.update(event, t));
    }
    assert!(!lock.update(Event::Program(false), t));
}

#[test]
fn changing_session_does_not_unlock_a_locked_screen() {
    let t = Instant::now();
    let mut lock = Lock::default();
    assert!(lock.update(Event::Active(false), t));
    assert!(!lock.update(Event::Active(true), t));
    assert!(lock.update(Event::Login(true), t));
    assert!(lock.update(Event::Active(false), t));
    assert!(lock.update(Event::Active(true), t));
    assert!(!lock.update(Event::Login(false), t));
}

#[test]
fn gnome_blanking_does_not_lock_or_keep_the_session_locked() {
    let mut lock = Lock::default();
    let now = Instant::now();
    assert!(saver_event(true, Some(false)).is_none());
    assert!(lock.update(Event::Login(true), now));
    assert!(saver_event(true, Some(true)).is_none());
    assert!(!lock.update(Event::Login(false), now));
}

#[test]
fn without_a_login_session_the_screen_saver_still_locks() {
    let mut lock = Lock::default();
    let now = Instant::now();
    assert!(lock.update(saver_event(true, None).unwrap(), now));
    assert!(!lock.update(saver_event(false, None).unwrap(), now));
}
