//! One Skydive session. Only the engine decides when the session is ready.
mod audio;
mod log;
mod mic;
pub use mic::VoiceInput;
mod negotiated;
mod pacing;
mod peer;
mod rate;
#[cfg(test)]
mod tests;
mod video;

use anyhow::{Result, anyhow};
use othersky_core::Picture;
use peer::{Media, Peer, Stream};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
    time::{Duration, Instant},
};
use tokio::{
    sync::{mpsc, oneshot, watch},
    task::JoinSet,
    time::timeout,
};
use tokio_util::sync::CancellationToken;
use webrtc::{
    data_channel::{DataChannel, DataChannelEvent},
    peer_connection::{RTCPeerConnectionState as State, RTCSessionDescription},
};

pub enum FromLink {
    Open,
    Text(String),
    Sound(Vec<i16>),
    Closed(Option<String>),
}

#[derive(Debug, Clone, Copy)]
pub struct Sent {
    pub epoch: u64,
    pub at: Instant,
}

pub struct Link {
    pc: Peer,
    #[cfg(test)]
    log: Arc<log::Counters>,
    offer: String,
    messages: mpsc::Sender<String>,
    pictures: mpsc::Sender<video::Request>,
    mic: Arc<mic::Mic>,
    _cancel: tokio_util::sync::DropGuard,
    desktop: mpsc::Sender<audio::Block>,
    route: watch::Sender<audio::Route>,
    jobs: JoinSet<()>,
    media: JoinSet<()>,
    stop: CancellationToken,
    drained: oneshot::Receiver<()>,
}

impl Link {
    pub async fn new(computer_sound: bool, out: mpsc::Sender<FromLink>) -> Result<Self> {
        Self::with_monitor(computer_sound, Arc::new(AtomicBool::new(true)), out).await
    }

    /// The audio tracks are negotiated once. Sharing computer sound can change at any time.
    pub async fn with_monitor(
        computer_sound: bool,
        monitor_enabled: Arc<AtomicBool>,
        out: mpsc::Sender<FromLink>,
    ) -> Result<Self> {
        Self::start(computer_sound, monitor_enabled, out)
            .await
            .map_err(|_| anyhow!("Could not start WebRTC"))
    }

    async fn start(
        computer_sound: bool,
        monitor_enabled: Arc<AtomicBool>,
        out: mpsc::Sender<FromLink>,
    ) -> Result<Self> {
        let addresses = if cfg!(test)
            || (cfg!(debug_assertions) && std::env::var_os("OTHERSKY_PRETEND").is_some())
        {
            vec!["127.0.0.1:0".into()]
        } else {
            vec!["0.0.0.0:0".into(), "[::]:0".into()]
        };
        let (pc, events, tracks) = peer::connect(addresses.clone(), addresses).await?;
        let (messages, rx) = mpsc::channel(64);
        let (pictures, frames) = mpsc::channel(1);
        let mic = Arc::new(mic::Mic::new(events.log.clone()));
        let (desktop, sound) = mpsc::channel(5);
        let (route, routing) = watch::channel(if computer_sound {
            audio::Route::MixPrimary
        } else {
            audio::Route::Voice
        });
        let (done, drained) = oneshot::channel();
        let stop = CancellationToken::new();
        let log = events.log.clone();
        let mut link = Self {
            #[cfg(test)]
            log: log.clone(),
            pc: pc.clone(),
            offer: String::new(),
            messages,
            pictures,
            mic: mic.clone(),
            _cancel: stop.clone().drop_guard(),
            desktop,
            route,
            jobs: JoinSet::new(),
            media: JoinSet::new(),
            stop: stop.clone(),
            drained,
        };
        if othersky_core::log::on() {
            link.jobs
                .spawn(log.clone().run(pc.clone(), events.state.subscribe()));
        }
        let primary = Stream::add(&pc, Media::Voice).await?;
        let secondary = if computer_sound {
            Some(Stream::add(&pc, Media::Desktop).await?)
        } else {
            None
        };
        let screen = Stream::add(&pc, Media::Screen).await?;
        log.video_ssrc.store(screen.ssrc, Relaxed);
        let dc = peer::channel(&pc).await?;
        // session.created may arrive in the same turn as the SCTP handshake.
        link.jobs.spawn(channel(
            dc,
            rx,
            out.clone(),
            events.state.subscribe(),
            stop.clone(),
            done,
        ));
        link.media.spawn(audio::receive(tracks, out.clone()));
        let transmit = audio::transmit(
            (primary, secondary),
            mic,
            (sound, monitor_enabled),
            routing,
            log.clone(),
            events.state.subscribe(),
            out,
        );
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()?;
        std::thread::Builder::new()
            .name("othersky-audio".into())
            .spawn(move || {
                runtime.block_on(async {
                    tokio::select! {
                        biased;
                        _ = stop.cancelled() => {}
                        _ = transmit => {}
                    }
                })
            })?;
        link.media.spawn(video::transmit(
            pc.clone(),
            screen,
            frames,
            log,
            events.state.subscribe(),
        ));
        pc.set_local_description(pc.create_offer(None).await?)
            .await?;
        link.offer = events.description(&pc).await?;
        Ok(link)
    }
    pub fn offer(&self) -> &str {
        &self.offer
    }
    pub async fn answer(&self, sdp: &str) -> Result<()> {
        let invalid = |_| anyhow!("Invalid WebRTC answer");
        let answer = RTCSessionDescription::answer(sdp.to_owned()).map_err(invalid)?;
        let parsed = answer.unmarshal().map_err(invalid)?;
        let directions = ["inactive", "sendonly", "recvonly", "sendrecv"];
        let session = directions
            .into_iter()
            .find(|d| parsed.has_attribute(d))
            .unwrap_or("sendrecv");
        let mut accepted = parsed
            .media_descriptions
            .iter()
            .filter(|m| m.media_name.media == "audio")
            .map(|m| {
                let direction = directions
                    .into_iter()
                    .find(|d| m.has_attribute(d))
                    .unwrap_or(session);
                m.media_name.port.value != 0 && matches!(direction, "recvonly" | "sendrecv")
            });
        let route = match (accepted.next(), accepted.next()) {
            (Some(true), Some(true)) => audio::Route::Separate,
            (Some(false), Some(true)) => audio::Route::MixSecondary,
            (Some(true), _) => *self.route.borrow(),
            _ => return Err(anyhow!("No audio input accepted")),
        };
        self.route.send_replace(route);
        self.pc
            .set_remote_description(answer)
            .await
            .map_err(|_| anyhow!("WebRTC answer rejected"))?;
        othersky_core::log::line(|| negotiated::names(&parsed));
        Ok(())
    }
    pub fn send(&self, text: String) -> Result<()> {
        self.messages
            .try_send(text)
            .map_err(|_| anyhow!("Command channel unavailable"))
    }
    /// A receipt is for this transmission, even for an unchanged picture.
    pub async fn picture(&self, picture: &Picture) -> Result<Sent> {
        let (tx, rx) = oneshot::channel();
        self.pictures
            .send((picture.clone(), tx))
            .await
            .map_err(|_| anyhow!("Video stopped"))?;
        rx.await.map_err(|_| anyhow!("Video stopped"))?
    }
    pub fn voice(&self, samples: &[i16]) {
        self.mic.push(samples);
    }
    pub fn microphone(&self) -> VoiceInput {
        VoiceInput(self.mic.clone())
    }
    pub fn computer_sound(&self, samples: &[i16]) {
        if let Ok(block) = samples.try_into() {
            let _ = self.desktop.try_send(block);
        }
    }
    pub async fn close(mut self) {
        // Only command results may drain while we wait for the peer.
        self.media.abort_all();
        self.stop.cancel();
        let _ = timeout(Duration::from_millis(100), &mut self.drained).await;
        self.jobs.shutdown().await;
        let _ = timeout(Duration::from_millis(200), self.pc.close()).await;
    }
}

async fn channel(
    dc: Arc<dyn DataChannel>,
    mut messages: mpsc::Receiver<String>,
    out: mpsc::Sender<FromLink>,
    mut state: watch::Receiver<State>,
    stop: CancellationToken,
    done: oneshot::Sender<()>,
) {
    let mut open = false;
    let reason = loop {
        tokio::select! {
            _ = stop.cancelled() => {
                messages.close();
                while let Some(text) = messages.recv().await {
                    if dc.send_text(&text).await.is_err() { break; }
                }
                // Give the last command result the remainder of the bounded close window.
                while matches!(dc.outstanding_bytes().await, Ok(n) if n > 0) {
                    tokio::time::sleep(Duration::from_millis(2)).await;
                }
                let _ = done.send(());
                return;
            }
            changed = state.changed() => {
                if changed.is_err() || matches!(*state.borrow(), State::Failed | State::Closed) {
                    break Some("Connection lost".into());
                }
            }
            Some(text) = messages.recv(), if open => {
                if dc.send_text(&text).await.is_err() {
                    break Some("Message failed".into());
                }
            }
            event = dc.poll() => {
                let event = match event {
                    Some(DataChannelEvent::OnOpen) => {
                        open = true;
                        FromLink::Open
                    }
                    Some(DataChannelEvent::OnMessage(msg)) => {
                        let Ok(text) = String::from_utf8(msg.data.to_vec()) else { continue };
                        FromLink::Text(text)
                    }
                    Some(DataChannelEvent::OnError) => break Some("Channel failed".into()),
                    Some(DataChannelEvent::OnClose) | None => break None,
                    _ => continue,
                };
                if out.send(event).await.is_err() { return; }
            }
        }
    };
    let _ = out.send(FromLink::Closed(reason)).await;
}
