mod identity;
#[cfg(test)]
#[path = "../../../tests/support/issuer.rs"]
mod issuer;
mod login;
mod service;
mod store;
#[cfg(test)]
mod tests;

use anyhow::{Result, anyhow};
use othersky_core::Account;
use reqwest::{Client, redirect::Policy};
use std::{
    fmt,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

#[derive(Debug, PartialEq, Eq)]
pub enum Refusal {
    SignIn,
    Expired,
    AllowanceUsedUp,
    Refused(Option<String>),
    Offline,
}

#[derive(Clone)]
pub struct Token {
    access: String,
    account: Option<String>,
}

impl Token {
    pub fn access_token(&self) -> &str {
        &self.access
    }
    pub fn account_id(&self) -> Option<&str> {
        self.account.as_deref()
    }
}

impl fmt::Debug for Token {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Token([redacted])")
    }
}

#[derive(Clone)]
pub struct Accounts {
    dir: PathBuf,
    http: Client,
    issuer: String,
    callback_ports: [u16; 2],
    browser_session: Arc<tokio::sync::Mutex<()>>,
    service: String,
    launch: Arc<dyn Fn(String) -> bool + Send + Sync>,
}

impl Accounts {
    pub fn open(state_dir: &Path) -> Result<Self> {
        store::prepare(state_dir)?;
        Ok(Self {
            dir: state_dir.to_owned(),
            http: client(true, Duration::from_secs(20))?,
            // Both localhost redirects are registered for the Codex OAuth client.
            callback_ports: [1455, 1457],
            browser_session: Arc::default(),
            issuer: "https://auth.openai.com".into(),
            service: "https://chatgpt.com".into(),
            launch: Arc::new(login::open_browser),
        })
    }

    /// Local test accounts never share storage with live accounts.
    #[cfg(debug_assertions)]
    pub fn pretend(state_dir: &Path, port: u16) -> Result<Self> {
        let dir = state_dir.join("pretend").join(port.to_string());
        store::prepare(&dir)?;
        let base = format!("http://127.0.0.1:{port}");
        Ok(Self {
            dir,
            http: client(false, Duration::from_secs(20))?,
            callback_ports: [0; 2],
            browser_session: Arc::default(),
            issuer: base.clone(),
            service: base,
            launch: Arc::new(login::open_browser),
        })
    }

    pub async fn status(&self) -> Account {
        let Ok(login) = self.login() else {
            return Account::SignedOut;
        };
        if login.expired(0)
            && let Err(error) = self.token().await
        {
            return match error {
                Refusal::SignIn => Account::SignedOut,
                Refusal::Expired => Account::Expired,
                _ => Account::Unavailable,
            };
        }
        Account::SignedIn("Signed in".into())
    }

    /// False means local sign-out succeeded but revocation was not confirmed.
    pub async fn sign_out(&self) -> Result<bool> {
        let _guard = self.lock().await?;
        let login = self.login();
        self.save(None)?;
        match login {
            Ok(login) => Ok(self.revoke(&login).await),
            Err(_) => Ok(true),
        }
    }

    pub async fn token(&self) -> Result<Token, Refusal> {
        let mut login = self.login()?;
        if login.expired(120) && login.refresh_token.is_some() {
            let _guard = self.lock().await.map_err(|_| Refusal::Offline)?;
            let current = self.login()?;
            let unchanged = current.subject == login.subject
                && current.access_token == login.access_token
                && current.refresh_token == login.refresh_token;
            login = if current.expired(0) || (unchanged && current.expired(120)) {
                let fresh = self.refresh(current).await?;
                self.save(Some(&fresh)).map_err(|_| Refusal::Offline)?;
                fresh
            } else {
                current
            };
        }
        if login.expired(0) {
            return Err(Refusal::Expired);
        }
        Ok(Token {
            access: login.access_token,
            account: login.account_id,
        })
    }
}

fn client(https: bool, timeout: Duration) -> Result<Client> {
    // The service moves its minimum oai-client-version. Leave that optional header out.
    let builder = Client::builder();
    let builder = if https { builder } else { builder.no_proxy() };
    builder
        .https_only(https)
        .redirect(Policy::none())
        .timeout(timeout)
        .user_agent(concat!(
            "Othersky/",
            env!("CARGO_PKG_VERSION"),
            " (linux) SkydiveEvents/1"
        ))
        .build()
        .map_err(|_| anyhow!("Could not start account connection"))
}
