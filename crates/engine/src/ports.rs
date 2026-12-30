//! Adapters enqueue work and return immediately. In particular, no adapter may
//! wait for a remote operation on the session loop. Each connection gets a
//! private Inbox, so a late callback cannot affect its successor.
use othersky_core::*;
use serde_json::Value;
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU64, Ordering},
};
use tokio::{sync::mpsc, time::Instant};
use tokio_util::sync::CancellationToken;

pub struct Parts {
    pub link: Box<dyn Link>,
    pub senses: Box<dyn Senses>,
    pub hands: Box<dyn Hands>,
    pub ink: Box<dyn Ink>,
}
pub enum Notice {
    Account(Account),
    Devices(Devices),
    Heard(bool),
    Trouble(Trouble),
}
pub trait Accounts: Send {
    fn check_login(&mut self, inbox: Inbox);
    fn refresh(&mut self);
    fn sign_in(&mut self, stop: CancellationToken);
    fn sign_out(&mut self);
    fn offer(&mut self, body: Value, inbox: Inbox);
    fn review(&mut self, review: othersky_planner::Review, inbox: Inbox);
}
pub trait Wake: Send {
    fn listen(&mut self, phrases: Option<[String; 2]>, microphone: &str);
}

#[derive(Clone)]
pub struct Inbox {
    pub(crate) tx: mpsc::UnboundedSender<(u64, Instant, Signal)>,
    pub stop: CancellationToken,
    pub(crate) counter: Arc<AtomicU64>,
    pub(crate) portal: Arc<othersky_portal::Shared>,
}
impl Inbox {
    pub(crate) fn sequence(&self) -> u64 {
        self.counter.load(Ordering::Acquire)
    }
    pub fn post(&self, signal: Signal) {
        self.post_at(signal, Instant::now())
    }
    pub fn post_at(&self, signal: Signal, at: Instant) {
        if !self.stop.is_cancelled() {
            let _ = self
                .tx
                .send((self.counter.fetch_add(1, Ordering::AcqRel) + 1, at, signal));
        }
    }
}
pub enum Signal {
    SignedIn,
    Layout(Layout),
    /// The desktop asks the person whether to share, in a window of its own.
    Asks,
    /// What hands can do here. On some desktops the person is asked first.
    Abilities(Abilities),
    Offer(String),
    Answer(Value),
    Open,
    Text(String),
    Closed,
    Picture(Picture),
    Unchanged,
    CaptureFailed,
    Delivered {
        serial: u64,
        success: bool,
    },
    Microphone(f32),
    ComputerSound(Vec<i16>),
    Sound(Vec<i16>, f32),
    /// One rising edge per spoken request, before streaming the utterance.
    SpeechStarted,
    /// They began or stopped talking.
    Talking(bool),
    /// Sent on each real mouse movement, excluding injected events.
    #[cfg(test)]
    Motion,
    /// A real click or key invalidates commands already waiting to run.
    #[cfg(test)]
    PersonInput,
    Refused {
        id: String,
        reason: OffLimits,
    },
    Cursor(Event),
    Landed {
        id: String,
        held: Vec<String>,
        success: bool,
    },
    Reviewed(Box<othersky_planner::Reviewed>),
    Trouble(Trouble),
}
pub type MicrophoneSink = Box<dyn Fn(&[i16]) + Send>;
pub trait Link: Send {
    fn open(&mut self, computer_sound: bool, inbox: Inbox);
    fn answer(&mut self, sdp: String);
    fn send(&mut self, text: String) -> bool;
    /// Report Delivered only after transport completion, including for repeats.
    fn picture(&mut self, serial: u64, picture: Picture);
    fn microphone(&self) -> MicrophoneSink;
    fn computer_sound(&mut self, samples: Vec<i16>);
    /// Detach synchronously. The loop spawns the returned close operation.
    fn close(&mut self) -> std::pin::Pin<Box<dyn Future<Output = ()> + Send>>;
}
pub trait Senses: Wake {
    fn transmit(&mut self, sink: Option<MicrophoneSink>);
    fn capture(&mut self) {}
    fn read(&mut self, _text: &str) {}
    fn devices(&mut self);
    /// Report Layout before the first Picture and on each display change.
    fn start(&mut self, options: &Options, inbox: Inbox);
    fn apply(&mut self, options: &Options);
    fn play(&mut self, samples: Vec<i16>);
    fn quiet(&mut self);
    fn stop(&mut self);
}
pub trait Hands: Send {
    /// Report Abilities once, or Trouble.
    fn start(&mut self, _inbox: Inbox) {}
    /// Return the latest real mouse movement and real click/key times.
    fn person(&mut self) -> (Option<Instant>, Option<Instant>) {
        (None, None)
    }
    fn sky(&self, _layout: &Layout) -> Option<[f32; 2]> {
        None
    }
    /// Run on the input thread. Recheck go before injecting, even if queued.
    fn run(
        &mut self,
        command_id: String,
        action: Action,
        layout: Layout,
        pace: Pace,
        go: Arc<AtomicBool>,
        inbox: Inbox,
    );
    /// Release held keys and buttons. The input thread owns the cursor until it exits or the person takes it.
    fn let_go(&mut self);
}
pub trait Ink: Send {
    /// Keep notes on a settings reconnect, even if screen geometry changed.
    fn layout(&mut self, layout: Layout, keep_notes: bool);
    fn begin_request(&mut self);
    /// Return the drawing with relative points resolved for the app.
    fn draw(&mut self, draw: Draw) -> Option<Draw>;
}
