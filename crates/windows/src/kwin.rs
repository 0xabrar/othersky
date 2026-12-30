//! Plasma 6. KWin can call out from a script, but cannot take a query from us.
//! Leave one call open and answer it with the next point or focus request.
use super::{Target, Windows};
use futures_util::StreamExt;
use std::{
    io::Write,
    sync::{Arc, Mutex, Weak, mpsc},
    thread,
    time::Duration,
};
use tokio::{sync::mpsc as queue, time::timeout};
use zbus::{Connection, Message, MessageStream};

const BUS: &str = "org.kde.KWin";
const SCRIPTING: &str = "org.kde.kwin.Scripting";
const PLUGIN: &str = "org.othersky.Windows";
const START: Duration = Duration::from_secs(1);
type Query = (String, mpsc::Sender<Target>);
struct Kwin {
    send: Option<queue::Sender<Query>>,
    worker: Option<thread::JoinHandle<()>>,
}

impl Drop for Kwin {
    fn drop(&mut self) {
        self.send.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

pub fn open() -> Option<Box<dyn Windows>> {
    Some(Box::new(shared()?))
}

/// Keep the script alive until the field closes, even if sharing stops first.
pub struct KwinFocus(Arc<Kwin>);

pub fn kwin_focus() -> Option<KwinFocus> {
    shared().map(KwinFocus)
}

impl Drop for KwinFocus {
    fn drop(&mut self) {
        self.0.ask("restore".into());
    }
}

fn shared() -> Option<Arc<Kwin>> {
    static CURRENT: Mutex<Weak<Kwin>> = Mutex::new(Weak::new());
    let mut current = CURRENT.lock().ok()?;
    if let Some(existing) = current.upgrade() {
        return Some(existing);
    }
    let (ready, started) = mpsc::channel();
    let (send, receive) = queue::channel(1);
    let worker = thread::Builder::new()
        .name("kwin".into())
        .spawn(move || {
            // A reconnect can start while the previous session is still shutting down.
            static SCRIPT: std::sync::Mutex<()> = std::sync::Mutex::new(());
            let Ok(_guard) = SCRIPT.lock() else { return };
            if let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                runtime.block_on(run(ready, receive));
            }
        })
        .ok()?;
    started.recv_timeout(START).ok()?;
    let kwin = Arc::new(Kwin {
        send: Some(send),
        worker: Some(worker),
    });
    *current = Arc::downgrade(&kwin);
    Some(kwin)
}

impl Kwin {
    fn ask(&self, request: String) -> Target {
        let (send, receive) = mpsc::channel();
        if self
            .send
            .as_ref()
            .unwrap()
            .try_send((request, send))
            .is_err()
        {
            return Target::Unknown;
        }
        receive
            .recv_timeout(
                super::ipc::deadline().saturating_duration_since(std::time::Instant::now()),
            )
            .unwrap_or(Target::Unknown)
    }
}

impl Windows for Arc<Kwin> {
    fn focused(&mut self) -> Target {
        self.ask("null".into())
    }
    fn at(&mut self, point: [i32; 2]) -> Target {
        self.ask(format!("[{},{}]", point[0], point[1]))
    }
}

async fn run(ready: mpsc::Sender<()>, receive: queue::Receiver<Query>) -> Option<()> {
    let bus = timeout(START, Connection::session()).await.ok()?.ok()?;
    let name = bus.unique_name()?.as_str();
    let mut file = tempfile::Builder::new().suffix(".js").tempfile().ok()?;
    let script = include_str!("kwin.js")
        .replace("@bus@", name)
        .replace("@pid@", &std::process::id().to_string());
    file.write_all(script.as_bytes()).ok()?;
    let path = file.path().to_str()?.to_owned();
    let mut messages = MessageStream::from(&bus);
    // KWin retains the registration if the process dies mid-session.
    timeout(
        START,
        bus.call_method(
            Some(BUS),
            "/Scripting",
            Some(SCRIPTING),
            "unloadScript",
            &PLUGIN,
        ),
    )
    .await
    .ok()?
    .ok()?;
    let loaded = timeout(
        START,
        bus.call_method(
            Some(BUS),
            "/Scripting",
            Some(SCRIPTING),
            "loadScript",
            &(&path, PLUGIN),
        ),
    )
    .await
    .ok()?
    .ok()?;
    let owner = loaded.header().sender()?.to_string();
    let id = loaded.body().deserialize::<i32>().ok()?;
    if id < 0 {
        return None;
    }
    let object = format!("/Scripting/Script{id}");
    let start = async {
        bus.call_method(
            Some(owner.as_str()),
            object.as_str(),
            Some("org.kde.kwin.Script"),
            "run",
            &(),
        )
        .await
        .ok()?;
        next(&mut messages, &owner).await
    };
    if let Ok(Some((first, answer))) = timeout(START, start).await
        && answer == "ready"
        && ready.send(()).is_ok()
    {
        drop(file);
        serve(&bus, &owner, &mut messages, first, receive).await;
    }
    let _ = timeout(
        START,
        bus.call_method(
            Some(owner.as_str()),
            "/Scripting",
            Some(SCRIPTING),
            "unloadScript",
            &PLUGIN,
        ),
    )
    .await;
    Some(())
}

async fn next(messages: &mut MessageStream, owner: &str) -> Option<(Message, String)> {
    loop {
        let call = messages.next().await?.ok()?;
        let h = call.header();
        if h.message_type() == zbus::message::Type::MethodCall
            && h.sender()?.as_str() == owner
            && h.path()?.as_str() == "/Othersky"
            && h.interface()?.as_str() == "org.othersky.Windows"
            && h.member()?.as_str() == "Next"
        {
            let answer = call.body().deserialize::<String>().ok()?;
            return Some((call, answer));
        }
    }
}

async fn serve(
    bus: &Connection,
    owner: &str,
    messages: &mut MessageStream,
    mut call: Message,
    mut receive: queue::Receiver<Query>,
) -> Option<()> {
    loop {
        // Qt expires a call after 25 seconds. Renew it while the person is idle.
        let (request, reply) = match timeout(Duration::from_secs(15), receive.recv()).await {
            Ok(Some((request, send))) => (request, Some(send)),
            Ok(None) => {
                let _ = bus.reply(&call.header(), &"").await;
                return Some(());
            }
            Err(_) => ("idle".into(), None),
        };
        let (new, answer) = timeout(START, async {
            bus.reply(&call.header(), &request).await.ok()?;
            next(messages, owner).await
        })
        .await
        .ok()??;
        call = new;
        if let Some(reply) = reply {
            let target = match answer.as_str() {
                "nothing" => Target::Nothing,
                id if id.starts_with("app:") && id.len() > 4 => Target::App(id[4..].into()),
                _ => Target::Unknown,
            };
            let _ = reply.send(target);
        }
    }
}
