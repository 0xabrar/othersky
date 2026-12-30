mod monitor;
use crate::devices::{Route, resolve};
use anyhow::{Context, Result};
use std::{process::Stdio, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    process::{Child, Command},
    sync::mpsc,
    task::JoinHandle,
    time::sleep,
};
use tokio_util::sync::CancellationToken;

pub fn level(samples: &[i16]) -> f32 {
    f32::from(
        samples
            .iter()
            .map(|s| s.unsigned_abs())
            .max()
            .unwrap_or_default(),
    ) / 32768.
}

fn pacat(route: Route, device: &str) -> Result<Child> {
    let mut command = Command::new("pacat");
    command
        .env_remove("RUNE_UNIX_BACKEND")
        .args([
            "--raw",
            "--format=s16le",
            "--rate=48000",
            "--channels=1",
            if route == Route::Mic {
                "--latency-msec=60"
            } else {
                "--latency-msec=40"
            },
            "--process-time-msec=20",
        ])
        .arg(format!("--device={device}"))
        .stderr(Stdio::null())
        .kill_on_drop(true);
    if route == Route::Speaker {
        command
            .arg("--playback")
            .stdin(Stdio::piped())
            .stdout(Stdio::null());
    } else {
        command
            .arg("--record")
            .stdout(Stdio::piped())
            .stdin(Stdio::null());
    }
    Ok(command.spawn()?)
}

type Callback = Box<dyn FnMut(&[i16]) + Send>;
enum Stream {
    Record(Callback),
    Play(mpsc::Receiver<Vec<u8>>),
}
impl Stream {
    async fn transfer(&mut self, route: Route, device: &str) -> Result<()> {
        if let Self::Record(callback) = self
            && route == Route::Monitor
        {
            return monitor::record(device, callback).await;
        }
        let mut child = pacat(route, device)?;
        match self {
            Self::Record(callback) => {
                let reader = child.stdout.as_mut().context("Missing audio input")?;
                let mut bytes = [0; 1920];
                let mut samples = [0; 960];
                loop {
                    reader.read_exact(&mut bytes).await?;
                    for (sample, b) in samples.iter_mut().zip(bytes.as_chunks::<2>().0) {
                        *sample = i16::from_le_bytes([b[0], b[1]]);
                    }
                    callback(&samples);
                }
            }
            Self::Play(queue) => {
                let mut writer = child.stdin.take().context("Missing audio output")?;
                while let Some(bytes) = tokio::select! { bytes=queue.recv()=>bytes, _=child.wait()=>anyhow::bail!("Audio output closed") }
                {
                    writer.write_all(&bytes).await?;
                }
                Ok(())
            }
        }
    }
    async fn run(mut self, route: Route, id: String) {
        loop {
            if let Ok(device) = resolve(route, &id).await {
                // Pulse can silently move a live stream on unplug. Check even
                // while samples are flowing so a returning device wins again.
                let changed = async {
                    loop {
                        sleep(Duration::from_secs(1)).await;
                        if resolve(route, &id).await.is_ok_and(|d| d != device) {
                            break;
                        }
                    }
                };
                tokio::select! {
                    _=changed=>continue,
                    result=self.transfer(route,&device.0)=>if result.is_ok(){return},
                }
            }
            sleep(Duration::from_millis(250)).await;
        }
    }
}

struct Worker(JoinHandle<()>);
impl Drop for Worker {
    fn drop(&mut self) {
        self.0.abort();
    }
}
fn record(
    route: Route,
    device: &str,
    on_samples: impl FnMut(&[i16]) + Send + 'static,
    stop: CancellationToken,
) -> Result<Worker> {
    let stream = Stream::Record(Box::new(on_samples));
    let id = device.to_owned();
    Ok(Worker(tokio::runtime::Handle::try_current()?.spawn(
        async move {
            stop.run_until_cancelled(stream.run(route, id)).await;
        },
    )))
}

pub struct Microphone {
    _worker: Worker,
}
impl Microphone {
    pub fn open(
        device: &str,
        on_samples: impl FnMut(&[i16]) + Send + 'static,
        stop: CancellationToken,
    ) -> Result<Self> {
        Ok(Self {
            _worker: record(Route::Mic, device, on_samples, stop)?,
        })
    }
}
pub struct ComputerSound {
    _worker: Worker,
}
impl ComputerSound {
    pub fn open(
        device: &str,
        on_samples: impl FnMut(&[i16]) + Send + 'static,
        stop: CancellationToken,
    ) -> Result<Self> {
        Ok(Self {
            _worker: record(Route::Monitor, device, on_samples, stop)?,
        })
    }
}

pub struct Speaker {
    device: String,
    handle: tokio::runtime::Handle,
    output: Option<(Worker, mpsc::Sender<Vec<u8>>)>,
}
impl Speaker {
    pub fn open(device: &str) -> Result<Self> {
        Ok(Self {
            device: device.into(),
            handle: tokio::runtime::Handle::try_current()?,
            output: None,
        })
    }
    pub fn play(&mut self, samples: &[i16]) {
        let (_, sender) = self.output.get_or_insert_with(|| {
            let (tx, rx) = mpsc::channel(10);
            (
                Worker(
                    self.handle
                        .spawn(Stream::Play(rx).run(Route::Speaker, self.device.clone())),
                ),
                tx,
            )
        });
        let _ = sender.try_send(samples.iter().flat_map(|s| s.to_le_bytes()).collect());
    }
    pub fn quiet(&mut self) {
        self.output = None;
    }
}

#[test]
fn peak_handles_minimum() {
    assert_eq!(level(&[]), 0.);
    assert_eq!(level(&[0, i16::MIN]), 1.);
}
