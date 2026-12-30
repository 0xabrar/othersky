use super::{
    Accounts, Refusal,
    store::{Login, field, now},
};
use anyhow::{Result, anyhow, bail, ensure};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use othersky_core::Account;
use reqwest::{Response, StatusCode, Url};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    net::SocketAddr,
    process::{Command, Stdio},
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
    time::{sleep, timeout},
};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

pub(super) const CLIENT: &str = "app_EMoamEEZ73f0CkXaXp7hrann";

const SCOPE: &str = "openid profile email offline_access";
const TOKEN: &str = "/oauth/token";

pub(super) fn open_browser(url: String) -> bool {
    [("xdg-open", None), ("gio", Some("open"))]
        .into_iter()
        .any(|(cmd, sub)| {
            Command::new(cmd)
                .args(sub)
                .env_remove("RUNE_UNIX_BACKEND")
                .arg(&url)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|s| s.success())
        })
}

pub(super) async fn checked(response: reqwest::Result<Response>) -> Result<Value> {
    response
        .and_then(Response::error_for_status)
        .map_err(|_| anyhow!("Sign-in failed"))?
        .json()
        .await
        .map_err(|_| anyhow!("Invalid sign-in response"))
}

fn required<'a>(data: &'a Value, key: &str) -> Result<&'a str> {
    field(data, key).ok_or_else(|| anyhow!("Incomplete sign-in response"))
}

fn expiration(data: &Value) -> Result<u64> {
    let current = now();
    let expires = if let Some(ttl) = data.get("expires_in").filter(|v| !v.is_null()) {
        ttl.as_u64().and_then(|n| current.checked_add(n))
    } else {
        // Some Codex grants only carry an expiry inside the access token.
        let payload = required(data, "access_token")?.split('.').nth(1);
        payload
            .and_then(|s| URL_SAFE_NO_PAD.decode(s).ok())
            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
            .and_then(|claims| claims["exp"].as_u64())
    };
    expires
        .filter(|t| *t > current)
        .ok_or_else(|| anyhow!("Missing token lifetime"))
}

impl Accounts {
    pub(super) async fn refresh(&self, mut login: Login) -> Result<Login, Refusal> {
        let refresh_token = login.refresh_token.as_deref().ok_or(Refusal::Expired)?;
        let request = self
            .http
            .post(format!("{}{TOKEN}", self.issuer))
            .json(&json!({
                "grant_type": "refresh_token",
                "client_id": CLIENT,
                "refresh_token": refresh_token,
            }));
        let response = request.send().await.map_err(|_| Refusal::Offline)?;
        let status = response.status();
        if status.is_client_error()
            && !matches!(
                status,
                StatusCode::REQUEST_TIMEOUT | StatusCode::TOO_MANY_REQUESTS
            )
        {
            return Err(Refusal::Expired);
        }
        let data = checked(Ok(response)).await.map_err(|_| Refusal::Offline)?;
        let expires_at = expiration(&data).map_err(|_| Refusal::Expired)?;
        let access = field(&data, "access_token").ok_or(Refusal::Expired)?;
        if let Some(token) = field(&data, "refresh_token") {
            login.refresh_token = Some(token.into());
        }
        if let Some(token) = field(&data, "id_token") {
            let identity = match self.verify(token, CLIENT, None).await {
                Ok(identity) => identity,
                Err(e) if e.is::<super::identity::KeysUnavailable>() => {
                    login.expires_at = 0;
                    self.save(Some(&login)).map_err(|_| Refusal::Offline)?;
                    return Err(Refusal::Offline);
                }
                Err(_) => return Err(Refusal::Expired),
            };
            if identity.sub != login.subject {
                return Err(Refusal::Expired);
            }
            if let Some(account_id) = identity.account_id() {
                login.account_id = Some(account_id);
            }
        }
        login.expires_at = expires_at;
        login.access_token = access.into();
        Ok(login)
    }

    pub(super) async fn revoke(&self, login: &Login) -> bool {
        let Some(refresh) = login.refresh_token.as_deref() else {
            return true;
        };
        for attempt in 0..2 {
            if attempt > 0 {
                sleep(Duration::from_millis(300)).await;
            }
            let result = self
                .http
                .post(format!("{}/oauth/revoke", self.issuer))
                .timeout(Duration::from_secs(3))
                .form(&[
                    ("token", refresh),
                    ("token_type_hint", "refresh_token"),
                    ("client_id", CLIENT),
                ])
                .send()
                .await;
            if let Ok(response) = result {
                if response.status() == StatusCode::OK {
                    return true;
                }
                if !response.status().is_server_error() {
                    break;
                }
            }
        }
        false
    }

    async fn exchange(
        &self,
        code: &str,
        redirect: &str,
        verifier: &str,
        nonce: &str,
    ) -> Result<Option<Login>> {
        let request = self.http.post(format!("{}{TOKEN}", self.issuer)).form(&[
            ("grant_type", "authorization_code"),
            ("client_id", CLIENT),
            ("code", code),
            ("redirect_uri", redirect),
            ("code_verifier", verifier),
        ]);
        let response = request
            .send()
            .await
            .map_err(|_| anyhow!("Sign-in failed"))?;
        if response.status() == StatusCode::BAD_REQUEST {
            if response
                .json::<Value>()
                .await
                .ok()
                .is_some_and(|v| v["error"] == "invalid_grant")
            {
                return Ok(None);
            }
            bail!("Sign-in failed");
        }
        let data = checked(Ok(response)).await?;
        let id_token = required(&data, "id_token")?;
        let identity = self.verify(id_token, CLIENT, Some(nonce)).await?;
        let login = Login {
            account_id: identity.account_id(),
            subject: identity.sub,
            access_token: required(&data, "access_token")?.into(),
            refresh_token: field(&data, "refresh_token").map(str::to_owned),
            expires_at: expiration(&data)?,
        };
        Ok(Some(login))
    }

    pub async fn sign_in(
        &self,
        stop: CancellationToken,
        progress: impl Fn(Account) + Send,
    ) -> Result<()> {
        let sign_in = async {
            progress(Account::SigningIn);
            let login = match self.browser().await? {
                Some(login) => login,
                // A consumed authorization code cannot be exchanged twice.
                None => self
                    .browser()
                    .await?
                    .ok_or_else(|| anyhow!("Sign-in code expired"))?,
            };
            let _guard = self.lock().await?;
            ensure!(!stop.is_cancelled(), "Sign-in canceled");
            self.save(Some(&login))
        };
        tokio::select! {
            biased;
            _ = stop.cancelled() => bail!("Sign-in canceled"),
            result = sign_in => result,
        }
    }

    async fn launch_url(&self, url: String) -> bool {
        let launch = self.launch.clone();
        tokio::task::spawn_blocking(move || launch(url))
            .await
            .unwrap_or(false)
    }

    async fn browser(&self) -> Result<Option<Login>> {
        let addresses = self
            .callback_ports
            .map(|port| SocketAddr::from(([127, 0, 0, 1], port)));
        let _session = self.browser_session.lock().await;
        let listener = TcpListener::bind(addresses.as_slice()).await?;
        let redirect = format!(
            "http://localhost:{}/auth/callback",
            listener.local_addr()?.port()
        );
        let state = Uuid::new_v4().simple().to_string();
        let nonce = Uuid::new_v4().simple().to_string();
        let verifier = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        let mut url = Url::parse(&format!("{}/oauth/authorize", self.issuer))?;
        url.query_pairs_mut().extend_pairs([
            ("response_type", "code"),
            ("client_id", CLIENT),
            ("id_token_add_organizations", "true"),
            ("codex_cli_simplified_flow", "true"),
            ("originator", "othersky"),
            ("redirect_uri", &redirect),
            ("scope", SCOPE),
            ("code_challenge", &challenge),
            ("code_challenge_method", "S256"),
            ("state", &state),
            ("nonce", &nonce),
        ]);
        let opened = self.launch_url(url.into());
        tokio::pin!(opened);
        let mut launching = true;
        let wait = async {
            loop {
                tokio::select! {
                    success = &mut opened, if launching => {
                        ensure!(success, "Could not open the browser");
                        launching = false;
                    }
                    accepted = listener.accept() => {
                        let (mut stream, _) = accepted?;
                        let request = callback(&mut stream, &state);
                        if let Ok(Ok(Some(code))) = timeout(Duration::from_secs(3), request).await {
                            return code
                        }
                    }
                }
            }
        };
        let code = timeout(Duration::from_secs(600), wait)
            .await
            .map_err(|_| anyhow!("Sign-in timed out"))??;
        self.exchange(&code, &redirect, &verifier, &nonce).await
    }
}

async fn callback(stream: &mut TcpStream, state: &str) -> Result<Option<Result<String>>> {
    let mut line = String::new();
    BufReader::new((&mut *stream).take(16384))
        .read_line(&mut line)
        .await?;
    let Some(target) = line
        .strip_prefix("GET ")
        .and_then(|s| s.split_once(' '))
        .map(|(s, _)| s)
    else {
        return Ok(None);
    };
    if !target.starts_with("/auth/callback?") {
        return Ok(None);
    }
    let url = Url::parse(&format!("http://127.0.0.1{target}"))?;
    // An older browser tab can still send a callback to this same port.
    let current = url
        .query_pairs()
        .filter(|(key, _)| key == "state")
        .map(|(_, value)| value)
        .eq([state]);
    let result = current.then(|| parse_callback(&url));
    let reply = if matches!(result, Some(Ok(_))) {
        "200 OK"
    } else {
        "400 Bad Request"
    };
    let response = format!(
        "HTTP/1.1 {reply}\r\nConnection: close\r\nContent-Type: text/plain\r\n\
         Cache-Control: no-store\r\n\r\nReturn to Othersky."
    );
    let _ = stream.write_all(response.as_bytes()).await;
    Ok(result)
}

fn parse_callback(url: &Url) -> Result<String> {
    let param = |name: &str| -> Result<Option<String>> {
        let mut pairs = url.query_pairs().filter(|(k, _)| k == name);
        let value = pairs.next().map(|(_, v)| v.into_owned());
        ensure!(pairs.next().is_none(), "Duplicate sign-in parameter");
        Ok(value)
    };
    ensure!(param("error")?.is_none(), "Sign-in refused");
    ensure!(
        param("client_id")?.is_none_or(|id| id == CLIENT),
        "Unexpected sign-in client"
    );
    param("code")?
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("Missing sign-in code"))
}
