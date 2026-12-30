use crate::ports::{Accounts, Inbox, Notice, Signal};
use othersky_account::{Accounts as Client, Refusal};
use othersky_core::Trouble;
use othersky_planner::{Review, Token, TokenSource};
use serde_json::Value;
use tokio::sync::mpsc::UnboundedSender;
use tokio_util::sync::CancellationToken;

#[derive(Clone)]
pub struct Service {
    client: Client,
    #[cfg(debug_assertions)]
    port: Option<u16>,
    updates: UnboundedSender<Notice>,
}
impl Service {
    /// Asking before a step is an extra the service may not know. It must never cost the session.
    async fn connect(&self, mut body: Value) -> Result<Value, Refusal> {
        let first = self.client.offer(&body).await;
        let Err(Refusal::Refused(_)) = &first else {
            return first;
        };
        let Some(extras) = body["session"]["computer"]["command_extensions"].as_array_mut() else {
            return first;
        };
        extras.retain(|name| name != "confirm");
        othersky_core::log::line(|| "refused with confirm, trying without".into());
        self.client.offer(&body).await
    }
    pub fn open(dir: &std::path::Path, updates: UnboundedSender<Notice>) -> anyhow::Result<Self> {
        if let Some(base) = std::env::var_os("OTHERSKY_PRETEND") {
            #[cfg(not(debug_assertions))]
            {
                let _ = base;
                anyhow::bail!("Pretend requires a debug build")
            }
            #[cfg(debug_assertions)]
            {
                let port = base
                    .to_str()
                    .and_then(pretend_port)
                    .ok_or_else(|| anyhow::anyhow!("Invalid local test address"))?;
                return Ok(Self {
                    client: Client::pretend(dir, port)?,
                    updates,
                    port: Some(port),
                });
            }
        }
        Ok(Self {
            client: Client::open(dir)?,
            updates,
            #[cfg(debug_assertions)]
            port: None,
        })
    }
    async fn status(&self) {
        let a = self.client.status().await;
        let _ = self.updates.send(Notice::Account(a));
    }
}
fn trouble(r: Refusal) -> Trouble {
    match r {
        Refusal::SignIn => Trouble::SignIn,
        Refusal::Expired => Trouble::SignInExpired,
        Refusal::AllowanceUsedUp => Trouble::AllowanceUsedUp,
        Refusal::Refused(s) => Trouble::Refused(s),
        Refusal::Offline => Trouble::Offline,
    }
}
impl TokenSource for Service {
    async fn token(&self) -> Option<Token> {
        let t = self.client.token().await.ok()?;
        Some(Token {
            bearer: t.access_token().into(),
            account_id: t.account_id().map(String::from),
        })
    }
}
impl Accounts for Service {
    fn check_login(&mut self, inbox: Inbox) {
        let client = self.client.clone();
        tokio::spawn(async move {
            inbox.post(match client.token().await {
                Ok(_) => Signal::SignedIn,
                Err(reason) => Signal::Trouble(trouble(reason)),
            });
        });
    }

    fn refresh(&mut self) {
        let me = self.clone();
        tokio::spawn(async move {
            me.status().await;
        });
    }
    fn sign_in(&mut self, stop: CancellationToken) {
        let me = self.clone();
        tokio::spawn(async move {
            let result = me
                .client
                .sign_in(stop.clone(), |a| {
                    let _ = me.updates.send(Notice::Account(a));
                })
                .await;
            if stop.is_cancelled() {
                return;
            }
            me.status().await;
            if let Err(error) = result
                && !stop.is_cancelled()
            {
                let trouble = if error
                    .downcast_ref::<std::io::Error>()
                    .is_some_and(|e| e.kind() == std::io::ErrorKind::AddrInUse)
                {
                    Trouble::SignInPortBusy
                } else {
                    Trouble::SignInFailed
                };
                let _ = me.updates.send(Notice::Trouble(trouble));
            }
        });
    }
    fn sign_out(&mut self) {
        let me = self.clone();
        tokio::spawn(async move {
            let result = me.client.sign_out().await;
            me.status().await;
            match result {
                Ok(true) => {}
                Ok(false) => {
                    let _ = me
                        .updates
                        .send(Notice::Trouble(Trouble::RevocationUnconfirmed));
                }
                Err(_) => {
                    let _ = me.updates.send(Notice::Trouble(Trouble::SignIn));
                }
            }
        });
    }
    fn offer(&mut self, body: Value, inbox: Inbox) {
        let me = self.clone();
        tokio::spawn(async move {
            // Rotation and its save must finish together, even if Stop wins.
            if inbox.stop.is_cancelled() {
                return;
            }
            if let Err(r) = me.client.token().await {
                inbox.post(Signal::Trouble(trouble(r)));
                return;
            }
            let result = tokio::select! {
                biased;
                _ = inbox.stop.cancelled() => return,
                result = me.connect(body) => result,
            };
            inbox.post(match result {
                Ok(body) => Signal::Answer(body),
                Err(r) => Signal::Trouble(trouble(r)),
            });
        });
    }
    fn review(&mut self, review: Review, inbox: Inbox) {
        let me = self.clone();
        tokio::spawn(async move {
            #[cfg(debug_assertions)]
            let result = match me.port {
                Some(port) => review.pretend(&me, port).await,
                None => review.run(&me).await,
            };
            #[cfg(not(debug_assertions))]
            let result = review.run(&me).await;
            inbox.post(Signal::Reviewed(Box::new(result)));
        });
    }
}

#[cfg(debug_assertions)]
fn pretend_port(base: &str) -> Option<u16> {
    let port = base.strip_prefix("http://127.0.0.1:")?;
    let n = port.parse::<u16>().ok()?;
    (n > 0 && port == n.to_string()).then_some(n)
}

#[cfg(all(test, debug_assertions))]
#[test]
fn only_an_exact_local_server_can_override_the_service() {
    assert_eq!(pretend_port("http://127.0.0.1:8080"), Some(8080));
    for bad in [
        "http://127.0.0.1:0",
        "http://127.0.0.1:80/path",
        "http://127.0.0.1:80@other",
        "http://localhost:80",
        "https://127.0.0.1:80",
        "http://127.0.0.1:65536",
    ] {
        assert_eq!(pretend_port(bad), None)
    }
}

#[cfg(all(test, debug_assertions))]
#[tokio::test]
async fn cancelling_an_offer_keeps_the_rotated_login() -> anyhow::Result<()> {
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
        sync::mpsc,
    };
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let port = listener.local_addr()?.port();
    let dir = std::env::temp_dir().join(format!("othersky-rotation-{}-{port}", std::process::id()));
    std::fs::create_dir(&dir)?;
    let client = Client::pretend(&dir, port)?;
    std::fs::write(
        dir.join("pretend").join(port.to_string()).join("auth.json"),
        br#"{"subject":"fake","access_token":"old","refresh_token":"fake","expires_at":1}"#,
    )?;
    let (updates, mut notices) = mpsc::unbounded_channel();
    let mut service = Service {
        client,
        port: Some(port),
        updates,
    };
    let stop = CancellationToken::new();
    let (tx, mut signals) = mpsc::unbounded_channel();
    service.offer(
        Value::Null,
        Inbox {
            tx,
            stop: stop.clone(),
            counter: Default::default(),
            portal: Default::default(),
        },
    );
    let (mut peer, _) =
        tokio::time::timeout(std::time::Duration::from_secs(2), listener.accept()).await??;
    drop(listener);
    let mut request = [0; 4096];
    assert!(peer.read(&mut request).await? > 0);
    stop.cancel();
    tokio::task::yield_now().await;
    let body = r#"{"access_token":"new","expires_in":3600}"#;
    let _ = peer
        .write_all(
            format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .as_bytes(),
        )
        .await;
    drop(peer);
    let saved = service.client.token().await.is_ok();
    std::fs::remove_dir_all(dir)?;
    assert!(saved);
    assert!(signals.try_recv().is_err() && notices.try_recv().is_err());
    Ok(())
}
