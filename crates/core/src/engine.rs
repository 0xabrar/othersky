//! The line between the app and the engine. The app sends intents and draws events.
use crate::{Draw, Layout, OffLimits, Options, Question};

#[derive(Clone, Debug, PartialEq)]
pub enum Intent {
    Start,
    /// Works at any time, and always lets go of the mouse and keyboard first.
    Stop,
    Say(String),
    Mute(bool),
    /// The person types to it where a move of the mouse would take the keyboard from them.
    Typing(bool),
    /// Drop the current work and let go of the mouse and keyboard, but stay on.
    Halt,
    Answer {
        id: String,
        yes: bool,
    },
    /// Takes effect at once. When Skydive has to be told at the start of a session, the engine
    /// reconnects by itself.
    Apply(Box<Options>),
    /// A new output arrangement may invalidate the current workspace crop.
    Screens(Box<Options>),
    SignIn,
    CancelSignIn,
    SignOut,
    /// Look at devices and sign-in again.
    Refresh,
    Quit,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Phase {
    #[default]
    Off,
    Connecting,
    Listening,
    Working,
    /// Skydive is checking an action for safety before it goes on.
    Checking,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Phase(Phase),
    /// What Skydive says it is doing. Empty when it says nothing.
    Task(String),
    /// The shared screen and how the picture maps to it. Comes before anything that has a place.
    Layout(Layout),
    /// The desktop asks the person whether to share, in a window that ours could cover.
    DesktopAsks,
    /// What works on this desktop. Comes once in each session, before `Listening`.
    Abilities(crate::Abilities),
    /// Draw our pointer only while hands has the mouse.
    Borrowed(bool),
    /// Where the pointer is heading, in picture pixels, and how long it takes.
    Pointer {
        to: [f32; 2],
        ms: u64,
    },
    /// The exact place while something is dragged, drawn or steered. The pointer adds nothing of
    /// its own there.
    PointerAt([f32; 2]),
    /// Every point is an absolute picture pixel by now.
    Draw(Draw),
    Ask(Question),
    /// The question was answered, taken back or ran out of time.
    AskOver(String),
    /// The person took the mouse or keyboard, so everything waits until they stop.
    Yielding(bool),
    /// Whether something is being done to the computer right now. `Phase::Working` lasts longer,
    /// because it also covers the time Skydive takes to think between two steps.
    Busy(bool),
    /// The person is talking, by the speech detector and not by loudness.
    Talking(bool),
    /// 0 to 1. The person's voice.
    Hearing(f32),
    /// 0 to 1. Skydive's voice.
    Speaking(f32),
    Plan(Plan),
    Account(Account),
    Devices(Devices),
    /// A start or stop phrase was heard.
    Heard {
        start: bool,
    },
    Trouble(Trouble),
}

/// What the second model is up to, for the words beside the sky.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    pub goal: String,
    pub step: String,
    /// A question for the person, who answers by typing or talking.
    pub question: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Account {
    #[default]
    Checking,
    SignedOut,
    SigningIn,
    SignedIn(String),
    Unavailable,
    Expired,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Devices {
    pub microphones: Vec<Device>,
    pub speakers: Vec<Device>,
    pub screens: Vec<Device>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    pub id: String,
    pub name: String,
}

/// Everything that can go wrong in a way the person should hear about. The app owns the words.
#[derive(Clone, Debug, PartialEq)]
pub enum Trouble {
    SignIn,
    SignInExpired,
    RevocationUnconfirmed,
    SignInFailed,
    SignInPortBusy,
    AllowanceUsedUp,
    /// Skydive turned the session down, with its own short reason when it gave one.
    Refused(Option<String>),
    Offline,
    /// The connection broke while it was on.
    Lost,
    /// It turned itself off after this many minutes without work or talk.
    Quiet(u8),
    /// Nobody answered a question in time, so it did not go ahead.
    Unanswered,
    /// The second model could not be reached twice, so the plan is paused.
    PlanPaused,
    Screen,
    SharingRefused,
    ScreenChanged,
    /// The screen it saw is gone. It never moves to another one by itself.
    Unplugged,
    Microphone,
    Speaker,
    Hands,
    Voice,
    /// Skydive tried something it may not do. The command failed and the session goes on.
    OffLimits(OffLimits),
    /// Skydive stopped itself for safety, with its own short reason.
    Blocked(String),
}

/// The result Skydive gets for each command.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Outcome {
    Done,
    Failed,
}
