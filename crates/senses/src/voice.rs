use crate::devices::{Route, resolve};
use anyhow::{Context, Result, ensure};
use std::process::Stdio;
use tokio::{io::AsyncWriteExt, process::Command, task::JoinHandle};

pub struct Voice {
    device: String,
    job: Option<JoinHandle<Result<()>>>,
}
impl Voice {
    pub fn open(device: &str) -> Self {
        Self {
            device: device.into(),
            job: None,
        }
    }
    pub fn read(&mut self, text: &str) -> Result<()> {
        self.stop();
        if text.trim().is_empty() {
            return Ok(());
        }
        self.job = Some(
            tokio::runtime::Handle::try_current()?.spawn(speak(self.device.clone(), text.into())),
        );
        Ok(())
    }
    pub fn is_reading(&self) -> bool {
        self.job.as_ref().is_some_and(|job| !job.is_finished())
    }
    pub fn stop(&mut self) {
        if let Some(job) = self.job.take() {
            job.abort()
        }
    }
}
impl Drop for Voice {
    fn drop(&mut self) {
        self.stop()
    }
}

async fn speak(device: String, text: String) -> Result<()> {
    let (sink, _) = resolve(Route::Speaker, &device).await?;
    // Keep answers off the command line. Both children die when the job is aborted.
    let mut synth = Command::new("espeak-ng")
        .env_remove("RUNE_UNIX_BACKEND")
        .args(["--stdin", "--stdout"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()?;
    let mut input = synth.stdin.take().context("Missing speech input")?;
    let mut audio = synth.stdout.take().context("Missing speech output")?;
    let mut play = Command::new("pacat")
        .env_remove("RUNE_UNIX_BACKEND")
        .args(["--playback", "--file-format=wav", "--latency-msec=40"])
        .arg(format!("--device={sink}"))
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()?;
    let mut output = play.stdin.take().context("Missing speech playback")?;
    tokio::try_join!(
        async move { input.write_all(text.as_bytes()).await },
        async move { tokio::io::copy(&mut audio, &mut output).await }
    )?;
    ensure!(
        synth.wait().await?.success() && play.wait().await?.success(),
        "Speech unavailable"
    );
    Ok(())
}
