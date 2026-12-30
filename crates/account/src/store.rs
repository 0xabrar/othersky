use super::{Accounts, Refusal};
use anyhow::{Result, anyhow};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    fs::{self, File, TryLockError},
    io::{self, Write},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::Path,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use uuid::Uuid;

#[derive(Serialize, Deserialize)]
pub(super) struct Login {
    pub subject: String,
    pub access_token: String,
    pub account_id: Option<String>,
    pub refresh_token: Option<String>,
    pub expires_at: u64,
}

pub(super) fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

pub(super) fn field<'a>(data: &'a Value, key: &str) -> Option<&'a str> {
    data.get(key)?
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

impl Login {
    pub fn expired(&self, margin: u64) -> bool {
        self.expires_at <= now() + margin
    }
}

pub(super) fn prepare(dir: &Path) -> Result<()> {
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)
        .map_err(|_| anyhow!("Could not open account folder"))?;
    match File::options()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(dir.join("auth.json"))
    {
        Ok(mut file) => file.write_all(b"null"),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Ok(()),
        Err(e) => Err(e),
    }
    .map_err(|_| anyhow!("Could not prepare sign-in"))
}

impl Accounts {
    pub(super) fn login(&self) -> Result<Login, Refusal> {
        let bytes = fs::read(self.dir.join("auth.json")).map_err(|_| Refusal::SignIn)?;
        serde_json::from_slice::<Login>(&bytes)
            .ok()
            .filter(|l| !l.access_token.trim().is_empty() && !l.subject.trim().is_empty())
            .ok_or(Refusal::SignIn)
    }

    pub(super) async fn lock(&self) -> Result<File> {
        let file = File::options()
            .create(true)
            .append(true)
            .mode(0o600)
            .open(self.dir.join("auth.lock"))?;
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(file),
                Err(TryLockError::WouldBlock) => {
                    tokio::time::sleep(Duration::from_millis(25)).await
                }
                Err(TryLockError::Error(e)) => return Err(e.into()),
            }
        }
    }

    pub(super) fn save(&self, login: Option<&Login>) -> Result<()> {
        let path = self.dir.join(format!(".auth-{}", Uuid::new_v4()));
        let mut file = File::options()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&path)?;
        let result = (|| -> io::Result<()> {
            file.write_all(&serde_json::to_vec(&login)?)?;
            file.sync_all()?;
            fs::rename(&path, self.dir.join("auth.json"))?;
            File::open(&self.dir)?.sync_all()
        })();
        if result.is_err() {
            let _ = fs::remove_file(path);
        }
        result.map_err(|_| anyhow!("Could not save sign-in"))
    }
}
