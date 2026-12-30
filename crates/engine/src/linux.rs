use crate::ports::*;
use othersky_core::*;
use othersky_hands::{Hands as Input, Miss, Person};
use othersky_link::{FromLink, Link as Peer};
use othersky_senses::{self as media, ComputerSound, Look, Microphone, Screen, Speaker, Voice};
use othersky_wake::Ear;
use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
        mpsc as blocking,
    },
    time::Duration,
};
use tokio::{
    sync::{mpsc, watch},
    task::JoinSet,
    time::Instant,
};
use tokio_util::sync::CancellationToken;

pub(super) fn open(
    state_dir: PathBuf,
    limits: Arc<dyn Limits>,
    updates: mpsc::UnboundedSender<Notice>,
) -> Parts {
    let monitor_enabled = Arc::new(AtomicBool::new(false));
    Parts {
        link: Box::new(Rtc {
            monitor_enabled: monitor_enabled.clone(),
            ..Default::default()
        }),
        senses: Box::new(Desktop::new(
            state_dir.join("wake"),
            updates,
            monitor_enabled,
        )),
        hands: Box::new(Keyboard {
            worker: None,
            limits,
            tx: None,
            person: None,
        }),
        ink: Box::<Overlay>::default(),
    }
}

#[derive(Default)]
struct Rtc {
    monitor_enabled: Arc<AtomicBool>,
    peer: Arc<OnceLock<Peer>>,
    jobs: JoinSet<()>,
    inbox: Option<Inbox>,
}
impl Link for Rtc {
    fn open(&mut self, sound: bool, inbox: Inbox) {
        self.inbox = Some(inbox.clone());
        let peer = self.peer.clone();
        let (tx, mut rx) = mpsc::channel(64);
        let events = inbox.clone();
        self.jobs.spawn(async move {
            while let Some(event) = rx.recv().await {
                events.post(match event {
                    FromLink::Open => Signal::Open,
                    FromLink::Text(s) => Signal::Text(s),
                    FromLink::Sound(samples) => {
                        let level = media::level(&samples);
                        Signal::Sound(samples, level)
                    }
                    FromLink::Closed(_) => Signal::Closed,
                })
            }
        });
        let monitor = self.monitor_enabled.clone();
        self.jobs.spawn(async move {
            match Peer::with_monitor(sound, monitor, tx).await {
                Ok(link) => {
                    let offer = link.offer().to_owned();
                    if peer.set(link).is_ok() {
                        inbox.post(Signal::Offer(offer))
                    }
                }
                Err(_) => inbox.post(Signal::Trouble(Trouble::Offline)),
            }
        });
    }
    fn answer(&mut self, sdp: String) {
        let peer = self.peer.clone();
        let Some(inbox) = self.inbox.clone() else {
            return;
        };
        self.jobs.spawn(async move {
            if let Some(link) = peer.get()
                && link.answer(&sdp).await.is_err()
            {
                inbox.post(Signal::Closed)
            }
        });
    }
    fn send(&mut self, text: String) -> bool {
        self.peer.get().is_some_and(|link| link.send(text).is_ok())
    }
    fn picture(&mut self, serial: u64, picture: Picture) {
        while self.jobs.try_join_next().is_some() {}
        let peer = self.peer.clone();
        let Some(inbox) = self.inbox.clone() else {
            return;
        };
        self.jobs.spawn(async move {
            let Some(link) = peer.get() else { return };
            let sent = link
                .picture(&picture)
                .await
                .ok()
                .filter(|s| s.epoch == picture.epoch);
            let at = sent.map_or_else(Instant::now, |s| s.at.into());
            inbox.post_at(
                Signal::Delivered {
                    serial,
                    success: sent.is_some(),
                },
                at,
            );
        });
    }
    fn microphone(&self) -> MicrophoneSink {
        let talking = std::cell::Cell::new(false);
        let input = self.peer.get().map(Peer::microphone);
        let inbox = self.inbox.clone();
        Box::new(move |samples| {
            if let (Some(input), Some(inbox)) = (&input, &inbox) {
                if input.feed(samples) {
                    inbox.post(Signal::SpeechStarted);
                }
                let now = input.talking();
                if talking.replace(now) != now {
                    inbox.post(Signal::Talking(now))
                }
            }
        })
    }
    fn computer_sound(&mut self, s: Vec<i16>) {
        if let Some(link) = self.peer.get() {
            link.computer_sound(&s)
        }
    }
    fn close(&mut self) -> std::pin::Pin<Box<dyn Future<Output = ()> + Send>> {
        let mut old = std::mem::take(self);
        self.monitor_enabled = old.monitor_enabled.clone();
        Box::pin(async move {
            old.jobs.shutdown().await;
            if let Some(link) = Arc::into_inner(old.peer).and_then(OnceLock::into_inner) {
                link.close().await
            }
        })
    }
}

fn unplugged(error: &anyhow::Error) -> bool {
    error.is::<othersky_senses::Unplugged>()
        || matches!(
            error.downcast_ref::<othersky_portal::Failure>(),
            Some(othersky_portal::Failure::Unplugged)
        )
}

fn opening_error(error: anyhow::Error, fallback: Trouble) -> Trouble {
    use othersky_portal::Failure;
    if unplugged(&error) {
        return Trouble::Unplugged;
    }
    match error.downcast_ref::<Failure>() {
        Some(Failure::Refused) => Trouble::SharingRefused,
        // The next connection asks for the picture in another way.
        Some(Failure::NoPicture) => Trouble::ScreenChanged,
        _ => fallback,
    }
}
#[test]
fn a_start_without_a_picture_tries_again() {
    use othersky_portal::Failure;
    let opening = |failure: Failure| opening_error(failure.into(), Trouble::Screen);
    assert_eq!(opening(Failure::NoPicture), Trouble::ScreenChanged);
    assert_eq!(opening(Failure::Refused), Trouble::SharingRefused);
    assert_eq!(opening(Failure::Unplugged), Trouble::Unplugged);
    assert_eq!(opening(Failure::Failed), Trouble::Screen);
}

impl Drop for Keyboard {
    fn drop(&mut self) {
        self.tx.take();
        // The window provider unloads its compositor script on this thread.
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

struct Keyboard {
    worker: Option<std::thread::JoinHandle<()>>,
    limits: Arc<dyn Limits>,
    tx: Option<blocking::Sender<InputJob>>,
    person: Option<watch::Receiver<Person>>,
}
enum InputJob {
    Run(String, Action, Layout, Pace, Arc<AtomicBool>, Instant),
    Release,
}
impl Hands for Keyboard {
    fn sky(&self, layout: &Layout) -> Option<[f32; 2]> {
        layout.to_picture(self.limits.sky()?.map(|x| x as f32))
    }
    fn start(&mut self, inbox: Inbox) {
        let (tx, rx) = blocking::channel();
        let (report, person) = watch::channel(Person::default());
        self.person = Some(person);
        self.tx = Some(tx);
        let limits = self.limits.clone();
        let failed = inbox.clone();
        self.worker = std::thread::Builder::new()
            .name("othersky-input".into())
            .spawn(move || {
                let mut input = match Input::open_shared(limits, &inbox.portal) {
                    Ok(device) => device,
                    Err(error) => {
                        inbox.post(Signal::Trouble(opening_error(error, Trouble::Hands)));
                        return;
                    }
                };
                inbox.post(Signal::Abilities(input.abilities()));
                let events = inbox.clone();
                input.on_pointer(move |event| events.post(Signal::Cursor(event)));
                while !inbox.stop.is_cancelled() {
                    let job = rx.recv_timeout(Duration::from_millis(20));
                    let person = input.person();
                    report.send_if_modified(|prev| {
                        let changed = *prev != person;
                        *prev = person;
                        changed
                    });
                    match job {
                        Err(blocking::RecvTimeoutError::Disconnected) => break,
                        Err(blocking::RecvTimeoutError::Timeout) => continue,
                        Ok(InputJob::Release) => input.let_go(),
                        Ok(InputJob::Run(id, action, layout, pace, go, queued)) => {
                            if inbox.stop.is_cancelled() {
                                break;
                            }
                            // Close the gap between the loop's last input poll and actual injection.
                            if !matches!(action, Action::Release(_))
                                && (person
                                    .moved
                                    .is_some_and(|t| t.elapsed() < Duration::from_millis(1500))
                                    || person.acted.is_some_and(|t| t > queued.into_std()))
                            {
                                go.store(false, Ordering::Release);
                            }
                            let result = input.run(&action, &layout, pace, &go);
                            inbox.post(match result {
                                Err(Miss::OffLimits(reason)) => Signal::Refused { id, reason },
                                other => Signal::Landed {
                                    id,
                                    success: other.is_ok(),
                                    held: input.held(),
                                },
                            })
                        }
                    }
                }
                // Dropping the session’s Hands also restores the X11 cursor.
            })
            .ok();
        if self.worker.is_none() {
            failed.post(Signal::Trouble(Trouble::Hands))
        }
    }
    fn person(&mut self) -> (Option<Instant>, Option<Instant>) {
        let p = self
            .person
            .as_ref()
            .map(|rx| *rx.borrow())
            .unwrap_or_default();
        (p.moved.map(Into::into), p.acted.map(Into::into))
    }
    fn run(
        &mut self,
        id: String,
        a: Action,
        layout: Layout,
        pace: Pace,
        go: Arc<AtomicBool>,
        inbox: Inbox,
    ) {
        if !self.tx.as_ref().is_some_and(|tx| {
            tx.send(InputJob::Run(id, a, layout, pace, go, Instant::now()))
                .is_ok()
        }) {
            inbox.post(Signal::Trouble(Trouble::Hands))
        }
    }
    fn let_go(&mut self) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(InputJob::Release);
        }
    }
}

#[derive(Default)]
struct Overlay {
    canvas: Option<othersky_ink::Canvas>,
    layout: Option<Layout>,
    origins: [Option<[f32; 2]>; 9],
}
impl Ink for Overlay {
    fn layout(&mut self, layout: Layout, keep: bool) {
        self.origins.fill(None);
        if keep
            && self
                .layout
                .as_ref()
                .is_some_and(|l| l.screen == layout.screen && l.size == layout.size)
        {
            return;
        }
        self.canvas = Some(othersky_ink::Canvas::new(layout.clone()));
        self.layout = Some(layout);
    }
    fn begin_request(&mut self) {
        if let Some(canvas) = &mut self.canvas {
            canvas.begin_request()
        }
    }
    fn draw(&mut self, mut draw: Draw) -> Option<Draw> {
        let canvas = self.canvas.as_mut()?;
        // Canvas validates steps. Event::Draw needs the same path in absolute picture pixels.
        let mut origins = self.origins;
        let mut resolve = |slot: usize, p: &mut Spot| -> Option<()> {
            let mut out = [0.; 2];
            for (i, a) in p.iter_mut().enumerate() {
                out[i] = match *a {
                    Axis::At(x) => x,
                    Axis::By(d) => origins[slot]?[i] + d,
                    Axis::Stay => origins[slot]?[i],
                };
                *a = Axis::At(out[i]);
            }
            origins[slot] = Some(out);
            Some(())
        };
        match &mut draw {
            Draw::Clear => origins.fill(None),
            Draw::Stroke { pen, points, .. } => {
                if !(1..=7).contains(pen) {
                    return None;
                }
                for p in points {
                    resolve(*pen as usize, p)?
                }
            }
            Draw::Erase { points, .. } => {
                for p in points {
                    resolve(0, p)?
                }
            }
            Draw::Text { at: Some(p), .. } => resolve(8, p)?,
            _ => {}
        }
        canvas.draw(&draw).ok()?;
        self.origins = origins;
        Some(draw)
    }
}

// One microphone callback feeds the local listener before the session's mute gate.
#[derive(Default)]
struct Routes {
    session: Option<Inbox>,
    ear: Option<Ear>,
    sink: Option<MicrophoneSink>,
    phrases: Option<[String; 2]>,
}
impl Routes {
    fn feed(&mut self, s: &[i16]) {
        if let Some(ear) = &self.ear {
            ear.feed(s)
        }
        let Some(session) = &self.session else { return };
        let Some(send) = &self.sink else { return };
        if session.stop.is_cancelled() {
            return;
        }
        send(s);
        session.post(Signal::Microphone(media::level(s)))
    }
}
#[derive(Default)]
struct Playback {
    voice: Option<Voice>,
    until: Option<Instant>,
}

impl Playback {
    fn playing(&mut self, duration: Duration) {
        // Cover pacat's output buffer and the monitor's capture latency too.
        self.until = Some(Instant::now() + duration + Duration::from_millis(300));
    }

    fn allow_monitor(&mut self) -> bool {
        if self.voice.as_ref().is_some_and(Voice::is_reading) {
            self.playing(Duration::ZERO);
        }
        self.until.is_none_or(|until| Instant::now() >= until)
    }
}

struct Desktop {
    model: PathBuf,
    updates: mpsc::UnboundedSender<Notice>,
    routes: Arc<Mutex<Routes>>,
    listening: CancellationToken,
    mic: Option<Microphone>,
    device: String,
    session: Option<Inbox>,
    capture: Option<blocking::SyncSender<()>>,
    speaker: Option<Speaker>,
    monitor: Option<ComputerSound>,
    monitor_enabled: Arc<AtomicBool>,
    playback: Arc<Mutex<Playback>>,
    output: Option<String>,
    /// Whether it hears of microphones and speakers that come and go.
    watching: bool,
}
impl Desktop {
    fn new(
        model: PathBuf,
        updates: mpsc::UnboundedSender<Notice>,
        monitor_enabled: Arc<AtomicBool>,
    ) -> Self {
        Self {
            model,
            updates,
            routes: Default::default(),
            listening: CancellationToken::new(),
            mic: None,
            device: String::new(),
            session: None,
            capture: None,
            speaker: None,
            monitor: None,
            monitor_enabled,
            playback: Default::default(),
            output: None,
            watching: false,
        }
    }
    fn microphone(&mut self, device: &str) {
        let needed =
            self.session.is_some() || self.routes.lock().is_ok_and(|r| r.phrases.is_some());
        if self.device != device || !needed {
            self.mic = None
        }
        if !needed || self.mic.is_some() {
            return;
        }
        self.device = device.into();
        let routes = self.routes.clone();
        match Microphone::open(
            device,
            move |s| {
                if let Ok(mut r) = routes.lock() {
                    r.feed(s)
                }
            },
            CancellationToken::new(),
        ) {
            Ok(mic) => self.mic = Some(mic),
            Err(_) => {
                let _ = self.updates.send(Notice::Trouble(Trouble::Microphone));
            }
        }
    }
    fn screen(&mut self, share: Share, inbox: Inbox) {
        let (tx, rx) = blocking::sync_channel(1);
        self.capture = Some(tx);
        let failed = inbox.clone();
        if std::thread::Builder::new()
            .name("othersky-screen".into())
            .spawn(move || {
                let mut screen = match Screen::open_shared(&share, &inbox.portal, &inbox.stop) {
                    Ok(device) => device,
                    Err(error) => {
                        inbox.post(Signal::Trouble(opening_error(error, Trouble::Screen)));
                        return;
                    }
                };
                inbox.post(Signal::Layout(screen.layout().clone()));
                while rx.recv().is_ok() && !inbox.stop.is_cancelled() {
                    match screen.take() {
                        Ok(Look::Same) => inbox.post(Signal::Unchanged),
                        Ok(Look::New(p)) => inbox.post(Signal::Picture(p)),
                        Ok(Look::Moved(l)) => inbox.post(Signal::Layout(l)),
                        Err(error) if unplugged(&error) => {
                            inbox.post(Signal::Trouble(Trouble::Unplugged));
                            return;
                        }
                        Err(error) if error.is::<othersky_portal::Failure>() => {
                            let reason = if error.downcast_ref::<othersky_portal::Failure>()
                                == Some(&othersky_portal::Failure::Selection)
                            {
                                Trouble::ScreenChanged
                            } else {
                                Trouble::Screen
                            };
                            inbox.post(Signal::Trouble(reason));
                            return;
                        }
                        Err(_) => inbox.post(Signal::CaptureFailed),
                    }
                }
            })
            .is_err()
        {
            failed.post(Signal::Trouble(Trouble::Screen))
        }
    }
}
impl Wake for Desktop {
    fn listen(&mut self, phrases: Option<[String; 2]>, device: &str) {
        if let Ok(mut routes) = self.routes.lock() {
            let changed = routes.phrases != phrases;
            routes.phrases = phrases.clone();
            if let Some(p) = phrases {
                if let Some(ear) = &routes.ear {
                    if changed && ear.set_phrases(p).is_err() {
                        routes.ear = None;
                        self.listening.cancel();
                        let _ = self.updates.send(Notice::Trouble(Trouble::Voice));
                    }
                } else if changed || self.listening.is_cancelled() {
                    self.listening.cancel();
                    self.listening = CancellationToken::new();
                    let stop = self.listening.clone();
                    let model = self.model.clone();
                    let state = self.routes.clone();
                    let updates = self.updates.clone();
                    tokio::spawn(async move {
                        let events = updates.clone();
                        let cancel = stop.clone();
                        let ear = Ear::open(
                            p,
                            &model,
                            move |start| {
                                if !cancel.is_cancelled() {
                                    let _ = events.send(Notice::Heard(start));
                                }
                            },
                            stop.clone(),
                        )
                        .await;
                        if let Ok(mut routes) = state.lock()
                            && !stop.is_cancelled()
                        {
                            match ear {
                                Ok(e) => routes.ear = Some(e),
                                Err(_) => {
                                    stop.cancel();
                                    let _ = updates.send(Notice::Trouble(Trouble::Voice));
                                }
                            }
                        }
                    });
                }
            } else {
                self.listening.cancel();
                routes.ear = None;
            }
        }
        self.microphone(device)
    }
}
impl Senses for Desktop {
    fn transmit(&mut self, sink: Option<MicrophoneSink>) {
        if let Ok(mut routes) = self.routes.lock() {
            routes.sink = sink;
        }
    }
    fn devices(&mut self) {
        let updates = self.updates.clone();
        let look = move || {
            let updates = updates.clone();
            tokio::task::spawn_blocking(move || {
                if let Ok(d) = media::devices() {
                    let _ = updates.send(Notice::Devices(d));
                }
            });
        };
        look();
        if !std::mem::replace(&mut self.watching, true) {
            tokio::spawn(media::watch_devices(look));
        }
    }
    fn start(&mut self, o: &Options, inbox: Inbox) {
        if let Ok(mut routes) = self.routes.lock() {
            routes.session = Some(inbox.clone());
        }
        self.session = Some(inbox.clone());
        self.screen(o.share.clone(), inbox);
        self.apply(o)
    }
    fn capture(&mut self) {
        if let Some(tx) = &self.capture {
            let _ = tx.try_send(());
        }
    }
    fn apply(&mut self, o: &Options) {
        self.microphone(&o.microphone);
        let Some(inbox) = self.session.clone() else {
            return;
        };
        if self.output.as_ref() != Some(&o.speaker) {
            self.output = Some(o.speaker.clone());
            self.speaker = Speaker::open(&o.speaker).ok();
            self.monitor = None;
            self.playback = Default::default();
            if self.speaker.is_none() {
                inbox.post(Signal::Trouble(Trouble::Speaker))
            }
        }
        if let Ok(mut playback) = self.playback.lock() {
            if o.read_aloud {
                playback
                    .voice
                    .get_or_insert_with(|| Voice::open(&o.speaker));
            } else {
                playback.voice = None
            }
        }
        self.monitor_enabled
            .store(o.computer_sound, Ordering::Relaxed);
        if !o.computer_sound {
            self.monitor = None
        } else if self.monitor.is_none() {
            let out = inbox.clone();
            let playback = self.playback.clone();
            self.monitor = ComputerSound::open(
                &o.speaker,
                move |s| {
                    if playback.lock().is_ok_and(|mut p| p.allow_monitor()) {
                        out.post(Signal::ComputerSound(s.to_vec()))
                    }
                },
                inbox.stop.clone(),
            )
            .ok();
            if self.monitor.is_none() {
                inbox.post(Signal::Trouble(Trouble::Speaker))
            }
        }
    }
    fn play(&mut self, samples: Vec<i16>) {
        if let Some(s) = &mut self.speaker {
            if samples.iter().any(|s| s.unsigned_abs() > 32)
                && let Ok(mut playback) = self.playback.lock()
            {
                playback.playing(Duration::from_secs_f64(samples.len() as f64 / 48000.));
            }
            s.play(&samples)
        }
    }
    fn read(&mut self, text: &str) {
        if let Ok(mut playback) = self.playback.lock()
            && let Some(v) = &mut playback.voice
            && v.read(text).is_err()
        {
            let _ = self.updates.send(Notice::Trouble(Trouble::Voice));
        }
    }
    fn quiet(&mut self) {
        if let Some(s) = &mut self.speaker {
            s.quiet()
        }
        if let Ok(mut playback) = self.playback.lock()
            && let Some(v) = &mut playback.voice
        {
            v.stop()
        }
    }
    fn stop(&mut self) {
        self.session = None;
        if let Ok(mut r) = self.routes.lock() {
            r.session = None;
            r.sink = None;
            if r.phrases.is_none() {
                self.mic = None
            }
        }
        self.capture = None;
        self.monitor = None;
        self.speaker = None;
        self.playback = Default::default();
        self.output = None;
    }
}

#[tokio::test(start_paused = true)]
async fn monitor_waits_for_playback_and_its_tail() {
    let mut playback = Playback::default();
    assert!(playback.allow_monitor());
    playback.playing(Duration::from_millis(120));
    tokio::time::advance(Duration::from_millis(390)).await;
    assert!(!playback.allow_monitor());
    tokio::time::advance(Duration::from_millis(40)).await;
    assert!(playback.allow_monitor());
}
