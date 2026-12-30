//! What goes in and what comes out.
use super::*;

/// Something happened: the person, the engine or the desktop did it, or it came of a [`Do`].
#[derive(Debug)]
pub enum Input {
    Event(Event),
    /// Time has passed.
    Time,
    /// On or off, by the button or the sky itself.
    Power(Option<Click>),
    /// On or off, by a shortcut or the command.
    Toggle,
    /// The mute button. `press` is the person's last one, or None where no device can be read.
    Mute {
        press: Option<Option<Instant>>,
    },
    /// The mute shortcut. `person` is false when Skydive may have pressed it.
    ToggleMute {
        person: bool,
    },
    /// X11 says whose click just landed anywhere.
    Clicked {
        person: bool,
    },
    Away(Away),
    Escape(u32),
    /// The person typed this. `up` says that a question can be seen, here and below.
    Say {
        text: String,
        up: bool,
    },
    /// The question is drawn here now.
    Shown(String, [f32; 4]),
    /// Tab or Escape by the person, while a question is up.
    ChoiceKey {
        yes: bool,
        up: bool,
    },
    /// A click on the question that began at `down`. `press` as in [`Input::Mute`].
    Confirm {
        id: String,
        down: Instant,
        press: Option<Option<Instant>>,
        up: bool,
    },
    /// The question's window is gone.
    Lost,
    /// The sky can't be drawn right now, or `for_good`.
    Unseen {
        for_good: bool,
    },
    /// The question has faded out.
    Faded,
    Type,
    /// The settings button.
    Settings,
    Close,
    /// Something else needs the place of what is open.
    GiveWay,
    /// Othersky was started again.
    Again,
    /// The keyboard went to another window, or came back.
    Blur,
    Focus,
    /// The keyboard was given to something that isn't ours.
    Elsewhere,
    Problem(String, usize),
    /// A click on the notice.
    Help(usize),
    NoticeHover(bool),
    /// A note arrived.
    Arrived(u64),
    /// The mouse moved, and whether that was the person.
    Mouse(bool),
    Account,
    Refresh,
    /// New settings from the card. Opening at login is taken care of.
    Changed(Box<Settings>),
    /// The person has finished typing the phrases that start and stop it.
    Phrased,
    /// The sky was put here.
    Placed(Place),
    /// The sky was started here, and its own screen is gone.
    Stays(Place),
    /// The hidden pointer was made to look again.
    Nudged,
    /// The screens are these now.
    Screens(Vec<Screen>),
    /// The desktop forgot which screen was picked, so it will ask again.
    AskAgain,
    /// Choose new keys, for muting or the other one.
    Record(bool),
    /// The keyboard is ours for that now.
    Listening(bool),
    /// A key while new ones are chosen.
    Pressed(String, u16, bool),
    /// The chosen keys were taken, or why not.
    Chosen(usize, Result<(), String>),
    CancelRecord,
    /// The shortcuts are these now.
    Shortcuts(Pair),
    Add {
        what: Add,
        click: Option<Click>,
    },
    OpenConfig(PathBuf, Option<Click>),
    Quit(Option<Click>),
}
/// A line for the desktop's config.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Add {
    Shortcuts,
    Login,
}

/// Everything that is done about it. The order matters.
#[derive(Clone, Debug, PartialEq)]
pub enum Do {
    Tell(Intent),
    Answer {
        id: String,
        yes: bool,
        by: AnswerBy,
    },
    Layout(Layout),
    /// Our own pointer: it shows that it thinks, moves so that it arrives in time, is there now, or
    /// makes way for the person's.
    Think(bool),
    Aim {
        to: [f32; 2],
        ms: u64,
    },
    Follow([f32; 2]),
    Leave,
    /// This connection is over, and with it everything that belongs to its picture.
    Disconnect,
    /// The session is over: take away what it drew and what was typed.
    Clear,
    /// The sky goes back to its chosen screen.
    GoHome,
    /// It is started here. If its chosen screen is gone, this is the chosen one from now on.
    Stay,
    /// The settings show this screen as the chosen one.
    ChosenScreen(String),
    /// Find out who clicks and presses Escape, from the devices themselves.
    WatchDevices,
    /// How loud the person is, for the settings.
    Meter(f32),
    Account(Account),
    Devices(Devices),
    Draw(Draw),
    /// A new request begins, so old notes may give way.
    BeginRequest,
    PlanQuestion(Option<String>),
    Resize(u8),
    Ask {
        question: Question,
        /// Tab and Escape answer it.
        keys: bool,
    },
    QuestionAt([f32; 4]),
    PutAway {
        yes: bool,
        keys: bool,
    },
    /// The question is out of sight, so its window can go.
    TakeDown,
    Notice {
        message: String,
        page: usize,
    },
    HideNotice,
    Open {
        from: Pane,
        to: Pane,
        page: usize,
        /// What is typed answers the plan's question.
        answering: bool,
        on: bool,
        /// The screen Skydive sees right now.
        sees: Option<String>,
    },
    ClosePane(Pane),
    /// What the settings say about a change that needs a new session.
    Fresh(Fresh),
    /// The sky gives the keyboard back.
    GiveBackKeys,
    /// Is the keyboard still in the settings?
    LookForKeys,
    LookAtLogin,
    /// Everything of ours finds its place among other screens.
    Rearrange {
        show_sky: bool,
    },
    /// The button that takes a note away comes to the one under the mouse, or goes.
    Hover(bool),
    /// Escape takes back a right-click.
    NeverMind,
    Save,
    Listen(bool),
    StopListening,
    Recording(Recorder),
    /// The rows show the shortcuts again. True for one that was just taken.
    ShowShortcuts([bool; 2]),
    KeepShortcuts([bool; 2]),
    SettleShortcuts,
    Choose(usize, String),
    Add(Add),
    OpenConfig(PathBuf),
    Note(&'static str),
    Quit,
}
