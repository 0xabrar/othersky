//! System-wide shortcuts on Plasma and GNOME.
use super::{
    Pair, Report, Route, State,
    chord::parse_shortcut,
    gnome::{matches as gnome_matches, taken as gnome_taken},
};
use anyhow::Result;
use ashpd::desktop::{
    Session,
    global_shortcuts::{GlobalShortcuts, NewShortcut, Shortcut},
};
use futures_util::StreamExt;
use othersky_core::APP_ID;
use othersky_desktops::OwnKeys;
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

pub(crate) const ACTIONS: [(&str, &str); 2] = [
    ("toggle", "Turn Othersky on or off"),
    ("mute", "Mute or unmute Othersky"),
];
type Change = (Pair, Report);
struct Portal(mpsc::UnboundedSender<Change>);

pub fn open(kept: OwnKeys) -> Result<Box<dyn Route>> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let (portal, registered) = rt.block_on(connect())?;
    let (tx, rx) = mpsc::unbounded_channel();
    std::thread::spawn(move || rt.block_on(run(portal, kept, registered, rx)));
    Ok(Box::new(Portal(tx)))
}
/// Whether [`open`] failed because this portal has no shortcuts at all, and not for a moment.
pub fn missing(error: &anyhow::Error) -> bool {
    use zbus::fdo::Error::{InvalidArgs, UnknownInterface, UnknownMethod, UnknownProperty};
    let bus = match error.downcast_ref() {
        Some(ashpd::Error::PortalNotFound(_)) => return true,
        Some(ashpd::Error::Zbus(bus)) => Some(bus),
        _ => error.downcast_ref::<zbus::Error>(),
    };
    match bus {
        // GNOME 46 calls it an invalid argument to ask for the version of what it doesn't have.
        Some(zbus::Error::FDO(why)) => matches!(
            **why,
            InvalidArgs(_) | UnknownInterface(_) | UnknownMethod(_) | UnknownProperty(_)
        ),
        Some(zbus::Error::MethodError(name, ..)) => matches!(
            name.as_str().strip_prefix("org.freedesktop.DBus.Error."),
            Some("InvalidArgs" | "UnknownInterface" | "UnknownMethod" | "UnknownProperty")
        ),
        _ => false,
    }
}

async fn connect() -> Result<(GlobalShortcuts, bool)> {
    let conn = zbus::Connection::session().await?;
    // Registration has to precede all portal calls on this connection.
    let registered =
        match ashpd::register_host_app_with_connection(conn.clone(), APP_ID.parse()?).await {
            Ok(()) | Err(ashpd::Error::PortalNotFound(_)) => true,
            Err(ashpd::Error::Zbus(zbus::Error::MethodError(name, ..))) => matches!(
                name.as_str(),
                "org.freedesktop.DBus.Error.UnknownMethod"
                    | "org.freedesktop.DBus.Error.UnknownInterface"
            ),
            Err(_) => false,
        };
    let portal = GlobalShortcuts::with_connection(conn).await?;
    portal.get_property::<u32>("version").await?;
    Ok((portal, registered))
}

impl Route for Portal {
    fn set(&mut self, keys: &Pair, report: Report) {
        if self.0.send((keys.clone(), report.clone())).is_err() {
            failed(keys, &report, "Shortcuts disconnected");
        }
    }
}

fn failed(keys: &Pair, report: &Report, reason: &str) {
    report.states(keys.each_ref().map(|k| {
        if k.is_empty() {
            State::NotSet
        } else {
            State::Failed(reason.into())
        }
    }));
}

fn trigger(shortcut: &str) -> String {
    shortcut
        .split('+')
        .map(|part| match part {
            "Ctrl" => "CTRL".into(),
            "Alt" => "ALT".into(),
            "Shift" => "SHIFT".into(),
            "Super" => "LOGO".into(),
            key => super::lines::keysym(key),
        })
        .collect::<Vec<_>>()
        .join("+")
}

fn id(i: usize, key: &str) -> String {
    // Both desktops keep the old keys for an existing id, even on a new session.
    format!("{}-{}", ACTIONS[i].0, trigger(key).replace('+', "-"))
}

// GNOME 48 returns a sentence, while the panel draws one keycap per part.
// Keep the desktop's wording if the user chose different keys in its dialog.
fn gnome_label<'a>(requested: &'a str, description: &'a str) -> &'a str {
    if let Some(combo) = description.strip_prefix("Press ")
        && let Ok((mask, key)) = parse_shortcut(requested)
        && gnome_matches(combo, mask, &trigger(key))
    {
        return requested;
    }
    description
}

// KGlobalAccel's action lookup accepts Qt::Key with Qt::KeyboardModifiers.
fn qt_key(mask: u16, key: &str) -> Option<i32> {
    let code = match key {
        "Space" => 32,
        "Plus" => 43,
        "Escape" => 0x01000000,
        "Tab" => 0x01000001,
        "Backspace" => 0x01000003,
        "Enter" => 0x01000004,
        "Insert" => 0x01000006,
        "Delete" => 0x01000007,
        "Home" => 0x01000010,
        "End" => 0x01000011,
        "Left" => 0x01000012,
        "Up" => 0x01000013,
        "Right" => 0x01000014,
        "Down" => 0x01000015,
        "PageUp" => 0x01000016,
        "PageDown" => 0x01000017,
        k if k.len() == 1 => k.as_bytes()[0].to_ascii_uppercase() as i32,
        _ => 0x0100002f + i32::from(key.strip_prefix('F')?.parse::<u8>().ok()?),
    };
    let bits = i32::from(mask);
    Some(code | ((bits & 1) << 25) | ((bits & 12) << 24) | ((bits & 64) << 22))
}

async fn taken(portal: &GlobalShortcuts, kept: OwnKeys, shortcut: &str) -> bool {
    let Ok((mask, key)) = parse_shortcut(shortcut) else {
        return false;
    };
    match kept {
        OwnKeys::InSettings => gnome_taken(mask, key),
        OwnKeys::InService => {
            let Some(code) = qt_key(mask, key) else {
                return false;
            };
            let Ok(proxy) = accel(portal).await else {
                return false;
            };
            let owner: Vec<String> = proxy.call("action", &(code,)).await.unwrap_or_default();
            owner.first().is_some_and(|app| app != APP_ID)
        }
    }
}

async fn accel(portal: &GlobalShortcuts) -> zbus::Result<zbus::Proxy<'static>> {
    zbus::Proxy::new(
        portal.connection(),
        "org.kde.kglobalaccel",
        "/kglobalaccel",
        "org.kde.KGlobalAccel",
    )
    .await
}
type Binding = Session<GlobalShortcuts>;

/// Plasma sends a press again and again while the keys are held, and GNOME a command.
#[derive(Default)]
pub struct Held([Option<Instant>; 2]);
impl Held {
    /// Whether this press is a new one. A release that got lost must not block the keys for good.
    pub fn press(&mut self, which: usize, now: Instant) -> bool {
        let last = self.0[which].replace(now);
        last.is_none_or(|t| now.duration_since(t) > Duration::from_secs(1))
    }
    fn release(&mut self, which: usize) {
        self.0[which] = None
    }
}

async fn list(portal: &GlobalShortcuts, session: &Binding) -> Result<Vec<Shortcut>> {
    Ok(portal
        .list_shortcuts(session, Default::default())
        .await?
        .response()?
        .shortcuts()
        .to_vec())
}

fn nameless(shortcut: &Shortcut) -> bool {
    shortcut.trigger_description().is_empty()
}
/// Plasma reserves a shortcut until it is told to forget it.
async fn forget(portal: &GlobalShortcuts, id: &str) {
    if let Ok(proxy) = accel(portal).await {
        let _: zbus::Result<bool> = proxy.call("unregister", &(APP_ID, id)).await;
    }
}
/// Forgets what is no longer wanted, such as one of the two that was taken out.
async fn tidy(portal: &GlobalShortcuts, keys: &Pair, has: &mut Vec<Shortcut>) {
    let wanted = [0, 1].map(|i| id(i, &keys[i]));
    let old = has.extract_if(.., |s| !wanted.iter().any(|id| s.id() == id));
    for shortcut in old.collect::<Vec<_>>() {
        forget(portal, shortcut.id()).await
    }
}
/// Plasma 6.8 lists what it has for us in every session, but tells only a session that asked for it
/// that the keys were pressed. It doesn't ask the person again for keys it already has.
async fn wake(
    portal: &GlobalShortcuts,
    session: &Binding,
    keys: &Pair,
    has: &[Shortcut],
) -> Result<()> {
    // One without a name is taken by another app, and it would ask for other keys.
    let named = |id: &str| has.iter().any(|s| s.id() == id && !nameless(s));
    let again = asks(keys, named);
    if !again.is_empty() {
        portal
            .bind_shortcuts(session, &again, None, Default::default())
            .await?
            .response()?;
    }
    Ok(())
}
/// What to ask for, for each shortcut whose id is wanted.
fn asks(keys: &Pair, wanted: impl Fn(&str) -> bool) -> Vec<NewShortcut> {
    let ours = keys.iter().enumerate().filter(|(_, key)| !key.is_empty());
    ours.map(|(i, key)| (id(i, key), ACTIONS[i].1, trigger(key)))
        .filter(|(id, ..)| wanted(id))
        .map(|(id, what, keys)| NewShortcut::new(id, what).preferred_trigger(keys.as_str()))
        .collect()
}

async fn bind(
    portal: &GlobalShortcuts,
    kept: OwnKeys,
    keys: &Pair,
) -> Result<(Binding, Vec<Shortcut>)> {
    let requested = asks(keys, |_| true);
    // An empty BindShortcuts crashes xdg-desktop-portal 1.20.3.
    anyhow::ensure!(!requested.is_empty());
    let mut session = portal.create_session(Default::default()).await?;
    let mut saved = list(portal, &session).await?;
    let has_all = |list: &[Shortcut]| {
        let mut wanted = keys.iter().enumerate().filter(|(_, k)| !k.is_empty());
        wanted.all(|(i, k)| list.iter().any(|s| s.id() == id(i, k)))
    };
    if has_all(&saved) && (kept == OwnKeys::InService || saved.len() == requested.len()) {
        if kept == OwnKeys::InService {
            tidy(portal, keys, &mut saved).await;
            wake(portal, &session, keys, &saved).await?;
        }
        return Ok((session, saved));
    }
    // GNOME 48 can return response 2 even on success. List the actual bindings.
    let result = portal
        .bind_shortcuts(&session, &requested, None, Default::default())
        .await;
    if kept == OwnKeys::InService {
        // Plasma 6.3 echoes even a taken key until a fresh session reads KGlobalAccel.
        session.close().await?;
        session = portal.create_session(Default::default()).await?;
    }
    let mut actual = list(portal, &session).await?;
    if kept == OwnKeys::InService {
        // Plasma 6.8 keeps an empty shortcut for each one the person said no to, and can still call
        // that a success. Keys of other apps were sorted out before. Ours from before stay.
        let refused = result.and_then(|r| r.response().map(drop)).is_err();
        if refused || actual.iter().any(nameless) {
            for s in actual.iter().filter(|s| nameless(s)) {
                forget(portal, s.id()).await
            }
            session.close().await?;
            anyhow::bail!("Not granted")
        }
        if has_all(&actual) {
            tidy(portal, keys, &mut actual).await;
            wake(portal, &session, keys, &actual).await?;
        }
        anyhow::ensure!(!actual.is_empty(), "No shortcuts granted");
        return Ok((session, actual));
    }
    if actual.is_empty() {
        session.close().await?;
        result?.response()?;
        anyhow::bail!("No shortcuts granted");
    }
    Ok((session, actual))
}

#[derive(Default)]
struct Active {
    keys: Pair,
    states: [State; 2],
    session: Option<std::sync::Arc<Binding>>,
    report: Option<Report>,
}

impl Active {
    fn which(&self, name: &str) -> Option<usize> {
        [0, 1]
            .into_iter()
            .find(|&i| !self.keys[i].is_empty() && name == id(i, &self.keys[i]))
    }
    fn update(&mut self, kept: OwnKeys, shortcuts: &[Shortcut]) {
        for (i, key) in self.keys.iter().enumerate() {
            if key.is_empty() {
                continue;
            }
            self.states[i] = shortcuts
                .iter()
                .find(|s| s.id() == id(i, key))
                .map(Shortcut::trigger_description)
                .filter(|s| !s.is_empty())
                .map_or(State::Taken, |s| {
                    let label = if kept == OwnKeys::InSettings {
                        gnome_label(key, s)
                    } else {
                        s
                    };
                    State::Set(label.into())
                });
        }
        if let Some(report) = &self.report {
            report.states(self.states.clone());
        }
    }

    async fn change(
        &mut self,
        portal: &GlobalShortcuts,
        kept: OwnKeys,
        mut keys: Pair,
        report: Report,
    ) {
        let mut states = self.states.clone();
        for i in 0..2 {
            if keys[i].is_empty() {
                states[i] = State::NotSet;
            } else if keys[i] != self.keys[i] && taken(portal, kept, &keys[i]).await {
                states[i] = State::Taken;
                if self.session.is_some() {
                    report.states(states);
                    return;
                }
                keys[i].clear();
            }
        }
        let none = keys.iter().all(String::is_empty);
        if let Some(session) = self.session.take() {
            if none && kept == OwnKeys::InService {
                for shortcut in list(portal, &session).await.unwrap_or_default() {
                    forget(portal, shortcut.id()).await
                }
            }
            let _ = session.close().await;
        }
        if none {
            *self = Self::default();
            report.states(states);
            return;
        }
        match bind(portal, kept, &keys).await {
            Ok((session, actual)) => {
                *self = Self {
                    keys,
                    states,
                    session: Some(session.into()),
                    report: Some(report),
                };
                self.update(kept, &actual);
            }
            Err(_) => {
                // Cancel on GNOME leaves the new session empty. Restore the old set once.
                if self.keys.iter().any(|k| !k.is_empty()) {
                    if let Ok((session, actual)) = bind(portal, kept, &self.keys).await {
                        self.session = Some(session.into());
                        self.update(kept, &actual);
                    } else if let Some(previous) = &self.report {
                        failed(&self.keys, previous, "Couldn’t restore shortcuts");
                    }
                }
                report.states([0, 1].map(|i| {
                    if keys[i] == self.keys[i] {
                        self.states[i].clone()
                    } else {
                        State::Failed("Shortcut wasn’t set".into())
                    }
                }));
            }
        }
    }
}

async fn run(
    portal: GlobalShortcuts,
    kept: OwnKeys,
    registered: bool,
    mut rx: mpsc::UnboundedReceiver<Change>,
) {
    let mut active = Active::default();
    while let Some((keys, report)) = rx.recv().await {
        if !registered {
            failed(&keys, &report, "Install Othersky to use shortcuts");
            continue;
        }
        active.change(&portal, kept, keys, report).await;
        while let Some(session) = active.session.clone() {
            let Ok(path) = serde_json::to_value(&*session) else {
                return;
            };
            let Ok(mut activated) = portal.receive_activated().await else {
                return;
            };
            let Ok(mut deactivated) = portal.receive_deactivated().await else {
                return;
            };
            let mut held = Held::default();
            let Ok(mut changed) = portal.receive_shortcuts_changed().await else {
                return;
            };
            let Ok(mut closed) = session.receive_closed().await else {
                return;
            };
            loop {
                tokio::select! {
                    request = rx.recv() => {
                        let Some((keys,report))=request else {return};
                        active.change(&portal,kept,keys,report).await;
                        break;
                    }
                    Some(event) = activated.next() => {
                        if path == event.session_handle().as_str()
                            && let Some(i) = active.which(event.shortcut_id())
                            && held.press(i, Instant::now())
                            && let Some(report) = &active.report { report.pressed(i); }
                    }
                    Some(event) = deactivated.next() => {
                        if path == event.session_handle().as_str()
                            && let Some(i) = active.which(event.shortcut_id()) { held.release(i); }
                    }
                    Some(event) = changed.next() => {
                        if path == event.session_handle().as_str() {active.update(kept, event.shortcuts());}
                    }
                    _ = closed.next() => {
                        if let Some(report) = &active.report {failed(&active.keys, report,"Shortcuts disconnected");}
                        active=Active::default();
                        break;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_portal_without_shortcuts_is_not_one_that_fails_for_a_moment() {
        let answer = |why: zbus::fdo::Error| missing(&zbus::Error::FDO(Box::new(why)).into());
        let said = "No such interface “org.freedesktop.portal.GlobalShortcuts”";
        assert!(answer(zbus::fdo::Error::InvalidArgs(said.into())));
        assert!(answer(zbus::fdo::Error::UnknownInterface(said.into())));
        assert!(!answer(zbus::fdo::Error::NoReply("busy".into())));
        assert!(!missing(&anyhow::anyhow!("Shortcut wasn’t set")));
    }
    #[test]
    fn gnome_shortcut_labels() {
        let saved = "Press <Control><Alt>a";
        assert_eq!(gnome_label("Ctrl+Alt+A", saved), "Ctrl+Alt+A");
        assert_eq!(gnome_label("Ctrl+Alt+T", saved), saved);
        assert_eq!(gnome_label("Super+A", saved), saved);
        assert_eq!(
            gnome_label("Super+Space", "Press <Super>space"),
            "Super+Space"
        );
    }

    #[test]
    fn held_keys_are_one_press() {
        let start = Instant::now();
        let t = |ms| start + Duration::from_millis(ms);
        let mut held = Held::default();
        assert!(held.press(0, t(0)));
        for ms in (600..4000).step_by(40) {
            assert!(!held.press(0, t(ms)));
        }
        assert!(held.press(1, t(4000)));
        held.release(0);
        assert!(held.press(0, t(4100)));
        // Its release never came.
        assert!(held.press(0, t(9000)));
    }

    #[test]
    fn desktop_keys() {
        assert_eq!(trigger("Ctrl+Alt+A"), "CTRL+ALT+a");
        assert_eq!(trigger("Super+Shift+PageDown"), "LOGO+SHIFT+Page_Down");
        assert_eq!(trigger("Super+,"), "LOGO+comma");
        assert_eq!(qt_key(12, "A"), Some(0x0c000041));
        assert_eq!(qt_key(64, "T"), Some(0x10000054));
        assert!(gnome_matches("<Alt>F2", 8, "F2"));
        assert!(gnome_matches("<Primary><Alt>a", 12, "A"));
        assert!(!gnome_matches("<Alt>F2", 12, "F2"));
        assert_ne!(id(0, "Ctrl+A"), id(0, "Ctrl+B"));
        assert_ne!(id(0, "Ctrl+A"), id(1, "Ctrl+A"));
    }
}
