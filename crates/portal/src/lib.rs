//! One grant per engine session. Both opening threads also share a failed request.
mod workspace;
use ashpd::{
    Error, PortalError,
    desktop::{PersistMode, ResponseError, Session, remote_desktop::*, screencast::*},
};
use futures_util::StreamExt;
use othersky_core::Share;
use othersky_desktops::{Quirks, Stream};
use std::{
    fs,
    io::Write,
    os::{
        fd::OwnedFd,
        unix::fs::{OpenOptionsExt, PermissionsExt},
    },
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Duration,
};
use tokio_util::sync::CancellationToken;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    Refused,
    Missing,
    Closed,
    Selection,
    /// The chosen monitor is gone.
    Unplugged,
    /// Only the pointer came. See [`draw_pointer`].
    NoPicture,
    Failed,
}
impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Refused => "Screen sharing was refused",
            Self::Missing => "Desktop portal unavailable",
            Self::Closed => "Desktop sharing ended",
            Self::Selection => "The shared monitor does not match the settings",
            Self::Unplugged => "The shared monitor was unplugged",
            Self::NoPicture => "The desktop sent no picture",
            Self::Failed => "Desktop portal failed",
        })
    }
}
impl std::error::Error for Failure {}
impl From<Error> for Failure {
    fn from(e: Error) -> Self {
        match e {
            Error::Response(ResponseError::Cancelled)
            | Error::Portal(PortalError::Cancelled(_) | PortalError::NotAllowed(_)) => {
                Self::Refused
            }
            Error::PortalNotFound(_) => Self::Missing,
            Error::Zbus(zbus::Error::MethodError(name, ..))
            | Error::Portal(PortalError::ZBus(zbus::Error::MethodError(name, ..))) => {
                match name.as_str() {
                    "org.freedesktop.DBus.Error.ServiceUnknown"
                    | "org.freedesktop.DBus.Error.NameHasNoOwner"
                    | "org.freedesktop.DBus.Error.UnknownMethod"
                    | "org.freedesktop.DBus.Error.UnknownInterface" => Self::Missing,
                    "org.freedesktop.DBus.Error.AccessDenied" => Self::Refused,
                    _ => Self::Failed,
                }
            }
            _ => Self::Failed,
        }
    }
}

/// Whether the desktop paints the pointer into the picture.
static DRAWN: AtomicBool = AtomicBool::new(false);
/// Mutter can count each move of the pointer as a frame and skip the picture right after it as too
/// early, so that none ever comes (GNOME/mutter#5179). With the pointer in the picture there is
/// nothing else to send. Then we no longer hear where it is, so this is only for when no picture
/// came. It holds for every grant from now on. False if it was so already.
pub fn draw_pointer() -> bool {
    !DRAWN.swap(true, Ordering::AcqRel)
}

type Grant = Result<Arc<Desktop>, Failure>;
#[derive(Default)]
pub struct Shared {
    share: Share,
    stop: CancellationToken,
    asks: Asks,
    grant: OnceLock<Grant>,
}
/// Called when the desktop asks the person, in a window of its own.
#[derive(Clone)]
struct Asks(Arc<dyn Fn() + Send + Sync>);
impl Default for Asks {
    fn default() -> Self {
        Self(Arc::new(|| {}))
    }
}
impl Shared {
    pub fn new(share: Share, stop: CancellationToken) -> Self {
        Self {
            share,
            stop,
            ..Self::default()
        }
    }
    pub fn when_it_asks(mut self, asks: impl Fn() + Send + Sync + 'static) -> Self {
        self.asks = Asks(Arc::new(asks));
        self
    }
    pub fn open(&self) -> Grant {
        self.grant
            .get_or_init(|| {
                let (send, recv) = mpsc::sync_channel(1);
                let stop = self.stop.clone();
                let share = self.share.clone();
                let asks = self.asks.clone();
                std::thread::Builder::new()
                    .name("othersky-portal".into())
                    .spawn(move || {
                        let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                            .enable_all()
                            .build()
                        else {
                            return;
                        };
                        rt.block_on(async {
                            tokio::select! {
                                biased;
                                _ = stop.cancelled() => {},
                                result = serve(share, asks, &send) => if let Err(e) = result {
                                    let _ = send.send(Err(e));
                                }
                            }
                        });
                    })
                    .map_err(|_| Failure::Failed)?;
                recv.recv().unwrap_or(Err(Failure::Closed))
            })
            .clone()
    }
}

#[derive(Clone)]
pub struct Monitor {
    pub node: u32,
    pub id: String,
    pub mapping: Option<String>,
    pub rect: [i32; 4],
}
pub enum Input {
    View,
    Eis(OwnedFd),
    Bus,
}
#[derive(Debug, PartialEq)]
pub enum Notify {
    /// From the top left of the shared monitor.
    Motion(f64, f64),
    Button(i32, bool),
    Scroll(bool, i32),
    Key(i32, bool),
    Symbol(i32, bool),
}
pub type Call = (Notify, mpsc::SyncSender<bool>);
pub struct Desktop {
    pub workspace: Option<workspace::Workspace>,
    pub monitor: Mutex<Monitor>,
    pub metadata: AtomicBool,
    pub video: Mutex<Option<OwnedFd>>,
    pub input: Mutex<Option<Input>>,
    pub pointer: Mutex<Option<[f32; 2]>>,
    closed: Arc<AtomicBool>,
    calls: tokio::sync::mpsc::UnboundedSender<Call>,
}
impl Desktop {
    /// The calls come out of the other end, so a test can be the portal.
    pub fn new(
        monitor: Monitor,
        workspace: Option<workspace::Workspace>,
        video: OwnedFd,
        input: Input,
    ) -> (Self, tokio::sync::mpsc::UnboundedReceiver<Call>) {
        let (calls, rx) = tokio::sync::mpsc::unbounded_channel();
        let desktop = Self {
            workspace,
            monitor: Mutex::new(monitor),
            metadata: AtomicBool::new(false),
            video: Mutex::new(Some(video)),
            input: Mutex::new(Some(input)),
            pointer: Mutex::default(),
            closed: Arc::default(),
            calls,
        };
        (desktop, rx)
    }
    pub fn screen_removed(&self) {
        self.closed.store(true, Ordering::Release);
    }
    pub fn check(&self) -> Result<(), Failure> {
        if self.closed.load(Ordering::Acquire) || self.calls.is_closed() {
            Err(Failure::Closed)
        } else {
            Ok(())
        }
    }
    pub fn notify(&self, mut event: Notify) -> Result<(), Failure> {
        // D-Bus takes stream-local coordinates. EIS uses the output directly.
        if let (Some(layout), Notify::Motion(x, y)) = (&self.workspace, &mut event) {
            *x += f64::from(layout.output.rect[0] - layout.stream[0]);
            *y += f64::from(layout.output.rect[1] - layout.stream[1]);
        }
        let (tx, rx) = mpsc::sync_channel(1);
        self.calls.send((event, tx)).map_err(|_| Failure::Closed)?;
        match rx.recv() {
            Ok(true) => Ok(()),
            _ => Err(Failure::Closed),
        }
    }
}

fn token_path() -> Option<PathBuf> {
    let state = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|p| PathBuf::from(p).join(".local/state")))?;
    // A previous multi-monitor grant must never override the single-monitor picker.
    Some(state.join("othersky/portal-single"))
}
/// Whether the desktop will share the same screen again without asking.
pub fn remembered() -> bool {
    token_path().as_deref().and_then(read_token).is_some()
}
/// Makes the desktop ask for a screen the next time.
pub fn forget() -> std::io::Result<()> {
    token_path().map_or(Ok(()), |path| save_token(&path, None))
}
/// What the desktop needs to share a screen again without asking, and which one that was: left,
/// top, width and height.
#[derive(Clone, Debug, PartialEq)]
struct Token {
    screen: [i32; 4],
    secret: String,
}
fn read_token(path: &Path) -> Option<Token> {
    let meta = path.symlink_metadata().ok()?;
    if !meta.is_file() || meta.permissions().mode() & 0o777 != 0o600 || meta.len() > 4096 {
        return None;
    }
    // One from before we kept the screen doesn't say what was chosen, so the person is asked again.
    let text = fs::read_to_string(path).ok()?;
    let (screen, secret) = text.split_once('\n')?;
    let screen: Result<Vec<i32>, _> = screen.split(' ').map(str::parse).collect();
    Some(Token {
        screen: screen.ok()?.try_into().ok()?,
        secret: Some(secret).filter(|s| !s.is_empty())?.into(),
    })
}
fn save_token(path: &Path, token: Option<&Token>) -> std::io::Result<()> {
    let Some(token) = token else {
        return match fs::remove_file(path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            r => r,
        };
    };
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    let mut out = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&tmp)?;
    let [x, y, w, h] = token.screen;
    let result =
        write!(out, "{x} {y} {w} {h}\n{}", token.secret).and_then(|()| fs::rename(&tmp, path));
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}
/// Whether a remembered choice gave another screen than the chosen one. GNOME 46 can take two
/// monitors of the same model for one another. With a single screen there is nothing to mix up, and
/// it may have moved when the other one went.
fn another_screen(chosen: [i32; 4], got: [i32; 4], screens: Option<usize>) -> bool {
    chosen != got && screens != Some(1)
}
// One portal stream. It may still hold the entire workspace, see [`Stream::Everything`].
fn one_screen<T>(streams: &[T]) -> Result<&T, Failure> {
    match streams {
        [one] => Ok(one),
        _ => Err(Failure::Selection),
    }
}
fn control(devices: DeviceType) -> bool {
    devices.contains(DeviceType::KEYBOARD | DeviceType::POINTER)
}

async fn serve(share: Share, asks: Asks, send: &mpsc::SyncSender<Grant>) -> Result<(), Failure> {
    let bus = zbus::Connection::session()
        .await
        .map_err(|_| Failure::Missing)?;
    let remote = RemoteDesktop::with_connection(bus.clone()).await?;
    let cast = Screencast::with_connection(bus).await?;
    let session = remote.create_session(Default::default()).await?;
    let mut closed = std::pin::pin!(session.receive_closed().await?);
    let path = token_path();
    let token = path.as_deref().and_then(read_token);
    let mut options =
        SelectDevicesOptions::default().set_devices(DeviceType::KEYBOARD | DeviceType::POINTER);
    if remote.version() >= 2 {
        options = options
            .set_persist_mode(PersistMode::ExplicitlyRevoked)
            .set_restore_token(token.as_ref().map(|t| &*t.secret));
    }
    remote.select_devices(&session, options).await?.response()?;
    let pointer = if DRAWN.load(Ordering::Acquire) {
        CursorMode::EMBEDDED
    } else {
        CursorMode::METADATA
    };
    cast.select_sources(
        &session,
        SelectSourcesOptions::default()
            .set_sources(SourceType::MONITOR)
            .set_cursor_mode(pointer)
            .set_multiple(false),
    )
    .await?
    .response()?;
    // The desktop says when the person has answered, but never that it asks. Without a remembered
    // choice it always does. With one it answers by itself, unless that is no longer good.
    const BY_ITSELF: Duration = Duration::from_secs(1);
    let mut answer = std::pin::pin!(remote.start(&session, None, Default::default()));
    let mut answered = None;
    if token.is_some() {
        answered = tokio::time::timeout(BY_ITSELF, &mut answer).await.ok()
    }
    let answer = match answered {
        Some(answer) => answer,
        None => {
            (asks.0)();
            answer.await
        }
    };
    let grant = answer?.response()?;
    // GNOME 48 answers a remembered choice whose screen is gone with a yes and no picture. Forget
    // it, so the person is asked again.
    if grant.streams().is_empty()
        && token.is_some()
        && path.as_deref().is_some_and(|p| save_token(p, None).is_ok())
    {
        let _ = session.close().await;
        return Box::pin(serve(share, asks, send)).await;
    }
    let stream = one_screen(grant.streams())?;
    let (x, y) = stream.position().unwrap_or_default();
    let (w, h) = stream.size().ok_or(Failure::Selection)?;
    if w <= 0
        || h <= 0
        || [x, y, w, h].iter().any(|v| v.unsigned_abs() > 1_000_000)
        || stream
            .source_type()
            .is_some_and(|s| s != SourceType::MONITOR)
    {
        return Err(Failure::Selection);
    }
    let screen = [x, y, w, h];
    let everything = Quirks::current().stream == Stream::Everything;
    if let Some(token) = &token
        && !everything
    {
        let screens = othersky_wlr::Display::open().map(|d| d.monitors().len());
        if another_screen(token.screen, screen, screens.ok()) {
            // Nothing has been looked at yet. The person has to say it once more.
            let _ = session.close().await;
            forget().map_err(|_| Failure::Selection)?;
            return Box::pin(serve(share, asks, send)).await;
        }
    }
    if let Some(path) = path {
        let token = grant.restore_token().map(|secret| Token {
            screen,
            secret: secret.into(),
        });
        let _ = save_token(&path, token.as_ref());
    }
    let node = stream.pipe_wire_node_id();
    let mut monitor = Monitor {
        node,
        id: stream
            .id()
            .or(stream.mapping_id())
            .map(str::to_owned)
            .unwrap_or_else(|| format!("stream-{node}")),
        mapping: stream.mapping_id().map(str::to_owned),
        rect: screen,
    };
    let workspace = if everything {
        let layout = workspace::Workspace::open([w, h], stream.position(), &share)?;
        monitor.id = layout.output.name.clone();
        monitor.rect = layout.output.rect;
        Some(layout)
    } else {
        stream.position().ok_or(Failure::Selection)?;
        None
    };
    let video = cast
        .open_pipe_wire_remote(&session, Default::default())
        .await?;
    let input = if !control(grant.devices()) {
        Input::View
    } else if remote.version() < 2 {
        Input::Bus
    } else {
        match remote.connect_to_eis(&session, Default::default()).await {
            Ok(fd) => Input::Eis(fd),
            Err(Error::RequiresVersion(..)) => Input::Bus,
            Err(Error::Portal(PortalError::ZBus(zbus::Error::MethodError(name, ..))))
                if matches!(
                    name.as_str(),
                    "org.freedesktop.DBus.Error.UnknownMethod"
                        | "org.freedesktop.DBus.Error.NotSupported"
                ) =>
            {
                Input::Bus
            }
            Err(e) => return Err(e.into()),
        }
    };
    let (desktop, mut rx) = Desktop::new(monitor, workspace, video, input);
    let ended = desktop.closed.clone();
    send.send(Ok(Arc::new(desktop)))
        .map_err(|_| Failure::Closed)?;
    loop {
        tokio::select! {
            _ = closed.next() => break,
            call = rx.recv() => {
                let Some((event, reply)) = call else { break };
                let result = tokio::time::timeout(Duration::from_millis(500), notify(&remote, &session, node, event)).await;
                let ok = matches!(result, Ok(Ok(())));
                let _ = reply.send(ok);
                if !ok { break }
            }
        }
    }
    ended.store(true, Ordering::Release);
    let _ = session.close().await;
    Ok(())
}
async fn notify(
    remote: &RemoteDesktop,
    s: &Session<RemoteDesktop>,
    node: u32,
    event: Notify,
) -> Result<(), Error> {
    let state = |down| {
        if down {
            KeyState::Pressed
        } else {
            KeyState::Released
        }
    };
    match event {
        Notify::Motion(x, y) => {
            remote
                .notify_pointer_motion_absolute(s, node, x, y, Default::default())
                .await
        }
        Notify::Button(code, d) => {
            remote
                .notify_pointer_button(s, code, state(d), Default::default())
                .await
        }
        Notify::Scroll(horizontal, n) => {
            remote
                .notify_pointer_axis_discrete(
                    s,
                    if horizontal {
                        Axis::Horizontal
                    } else {
                        Axis::Vertical
                    },
                    n,
                    Default::default(),
                )
                .await
        }
        Notify::Key(code, d) => {
            remote
                .notify_keyboard_keycode(s, code, state(d), Default::default())
                .await
        }
        Notify::Symbol(sym, d) => {
            remote
                .notify_keyboard_keysym(s, sym, state(d), Default::default())
                .await
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refuse_once() {
        let shared = Shared::default();
        let refusal = Failure::from(Error::Response(ResponseError::Cancelled));
        assert_eq!(refusal, Failure::Refused);
        assert_eq!(
            Failure::from(Error::Portal(PortalError::NotAllowed(String::new()))),
            refusal
        );
        assert!(shared.grant.set(Err(refusal)).is_ok());
        for _ in 0..2 {
            assert!(matches!(shared.open(), Err(Failure::Refused)));
        }
    }
    #[test]
    fn view_only_until_both_devices_granted() {
        for partial in [
            DeviceType::empty(),
            DeviceType::KEYBOARD,
            DeviceType::POINTER,
        ] {
            assert!(!control(partial));
        }
        assert!(control(DeviceType::KEYBOARD | DeviceType::POINTER));
    }
    #[test]
    fn a_remembered_choice_is_only_good_for_its_own_screen() {
        let (left, right) = ([0, 0, 1280, 720], [1280, 0, 1280, 720]);
        for screens in [None, Some(2), Some(3)] {
            assert!(another_screen(right, left, screens));
            assert!(!another_screen(right, right, screens));
        }
        // The other one was unplugged, so this one is at the left now.
        assert!(!another_screen(right, left, Some(1)));
    }
    #[test]
    fn accept_only_one_screen() {
        assert_eq!(one_screen::<u8>(&[]), Err(Failure::Selection));
        assert_eq!(one_screen(&[7]), Ok(&7));
        assert_eq!(one_screen(&[7, 8]), Err(Failure::Selection));
    }
    #[test]
    fn private_token_rotation() -> std::io::Result<()> {
        let tmp = std::process::Command::new("mktemp")
            .args(["-d", "/tmp/task.XXXXXXXX"])
            .output()?;
        assert!(tmp.status.success());
        let dir = PathBuf::from(String::from_utf8(tmp.stdout).unwrap().trim());
        let path = dir.join("restore");
        let token = |secret: &str| Token {
            screen: [-1280, 0, 1280, 720],
            secret: secret.into(),
        };
        save_token(&path, Some(&token("first")))?;
        assert_eq!(fs::metadata(&path)?.permissions().mode() & 0o777, 0o600);
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644))?;
        assert!(read_token(&path).is_none());
        save_token(&path, Some(&token("second")))?;
        assert_eq!(read_token(&path), Some(token("second")));
        // As it was written before it had the screen.
        fs::write(&path, "third")?;
        assert_eq!(read_token(&path), None);
        save_token(&path, None)?;
        fs::remove_dir(dir)
    }
}
