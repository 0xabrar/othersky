//! The settings the engine needs. The app stores these and more.

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Pace {
    Easy,
    #[default]
    Balanced,
    Fastest,
}
impl Pace {
    /// How long the pointer takes to get where it is going.
    pub fn glide_ms(self) -> u64 {
        match self {
            Pace::Easy => 480,
            Pace::Balanced => 175,
            Pace::Fastest => 0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Thinking {
    None,
    #[default]
    Low,
    Medium,
    High,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Share {
    #[default]
    Primary,
    /// This one, by id. No other screen may ever be captured.
    One(String),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Options {
    /// Empty means the system's choice.
    pub microphone: String,
    pub speaker: String,
    pub share: Share,
    pub computer_sound: bool,
    pub read_aloud: bool,
    pub pace: Pace,
    pub thinking: Thinking,
    pub instructions: String,
    /// A second model watches the screen and gives Skydive one step at a time.
    pub planner: bool,
    /// Off means the session never ends by itself.
    pub quiet_minutes: Option<u8>,
    /// Phrases to start and stop by voice. They are heard only on this computer.
    pub phrases: Option<[String; 2]>,
}
