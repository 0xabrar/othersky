//! Local recognition of start and stop phrases in 48 kHz mono PCM.
mod cache;
mod features;
mod listener;
mod network;
mod phrases;
mod search;

use anyhow::{Result, anyhow};
use listener::Listener;
use network::Network;
use phrases::Vocabulary;
use prost::Message;
use std::{
    path::Path,
    sync::mpsc::{RecvTimeoutError, SyncSender, sync_channel},
    time::Duration,
};
use tokio_util::sync::CancellationToken;

pub const DEFAULT_PHRASES: [&str; 2] = ["start othersky", "stop othersky"];

pub struct Ear {
    audio: SyncSender<Vec<i16>>,
    vocabulary: Vocabulary,
    changes: tokio::sync::watch::Sender<Vec<(bool, Vec<usize>)>>,
    stop: CancellationToken,
}

impl Ear {
    /// The callback receives true for start and false for stop, on the listener thread.
    pub async fn open(
        phrases: [String; 2],
        model_dir: &Path,
        mut on_heard: impl FnMut(bool) + Send + 'static,
        stop: CancellationToken,
    ) -> Result<Self> {
        let dir = tokio::select! {
            _ = stop.cancelled() => return Err(anyhow!("Listener stopped")),
            dir = cache::resolve(model_dir) => dir.map_err(|_| anyhow!("Could not get the wake model"))?,
        };
        let load = tokio::task::spawn_blocking(move || -> Result<_> {
            let vocab = Vocabulary::decode(std::fs::read(dir.join(cache::FILES[3]))?.as_slice())?;
            Ok((vocab, Network::open(&dir)?))
        });
        let (vocabulary, net) = tokio::select! {
            _ = stop.cancelled() => return Err(anyhow!("Listener stopped")),
            result = load => result.ok().and_then(Result::ok)
                .ok_or_else(|| anyhow!("Could not load the wake model"))?,
        };
        let paths = vocabulary.paths(&phrases)?;
        let mut listener =
            Listener::new(net, paths).map_err(|_| anyhow!("Could not prepare wake phrases"))?;
        let (audio, rx) = sync_channel::<Vec<i16>>(25);
        let (changes, mut updates) = tokio::sync::watch::channel(Vec::new());
        let stop = stop.child_token();
        let cancel = stop.clone();
        std::thread::Builder::new()
            .name("wake".into())
            .spawn(move || {
                while !cancel.is_cancelled() {
                    let input = match rx.recv_timeout(Duration::from_millis(100)) {
                        Ok(samples) => samples,
                        Err(RecvTimeoutError::Timeout) => continue,
                        Err(RecvTimeoutError::Disconnected) => break,
                    };
                    if updates.has_changed().unwrap_or(false)
                        && listener
                            .change(updates.borrow_and_update().clone())
                            .is_err()
                    {
                        break;
                    }
                    match listener.push(&input) {
                        Ok(Some(start))
                            if !cancel.is_cancelled() && !updates.has_changed().unwrap_or(true) =>
                        {
                            on_heard(start)
                        }
                        Ok(_) => (),
                        Err(_) => break,
                    }
                }
            })
            .map_err(|_| anyhow!("Could not start listener"))?;
        Ok(Self {
            audio,
            vocabulary,
            changes,
            stop,
        })
    }
    /// Drops audio on overload so the microphone never waits for inference.
    pub fn feed(&self, samples: &[i16]) {
        for frame in samples.chunks(960) {
            if self.stop.is_cancelled() || self.audio.try_send(frame.to_vec()).is_err() {
                break;
            }
        }
    }
    pub fn set_phrases(&self, phrases: [String; 2]) -> Result<()> {
        self.changes
            .send(self.vocabulary.paths(&phrases)?)
            .map_err(|_| anyhow!("Listener stopped"))
    }
}
impl Drop for Ear {
    fn drop(&mut self) {
        self.stop.cancel()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overload_drops_frames_and_drop_leaves_the_parent_running() -> Result<()> {
        let parent = CancellationToken::new();
        let (audio, rx) = sync_channel(1);
        let (changes, _) = tokio::sync::watch::channel(Vec::new());
        let ear = Ear {
            audio,
            vocabulary: Vocabulary::default(),
            changes,
            stop: parent.child_token(),
        };
        let stop = ear.stop.clone();
        ear.feed(&[7; 960]);
        ear.feed(&[8; 960]);
        assert_eq!(rx.try_recv()?, vec![7; 960]);
        assert!(rx.try_recv().is_err());
        drop(ear);
        assert!(stop.is_cancelled());
        assert!(!parent.is_cancelled());
        Ok(())
    }
}
