//! What the sky says. This is the only place that decides it, from plain facts, and the first line
//! of the table that is true wins. Nothing here changes what Othersky does: what Escape stops and
//! when a held key is let go is the engine's business.
//!
//! | What is true | What it says | Colour |
//! |---|---|---|
//! | Signing in, in the browser | Finish in your browser | dark |
//! | Off | Off | dark |
//! | Not connected yet | Connecting | dim |
//! | Skydive asks something | Your turn | orange |
//! | Escape twice, for 2 s | Stopped | blue |
//! | The person is talking, and it hears them | Listening | blue |
//! | The person has the mouse, and something waits for them | Paused | pink |
//! | Skydive checks an action for safety | Checking it's safe | pink |
//! | Something is being done, or was a moment ago | Working, or the task | pink |
//! | There is no microphone | No mic | grey |
//! | Muted | Muted | grey |
//! | Nothing of this | Listening | blue |

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mood {
    Off,
    SigningIn,
    Connecting,
    Listening,
    Muted,
    NoMicrophone,
    Working,
    Checking,
    Paused,
    Stopped,
    YourTurn,
}
impl Mood {
    pub fn off(self) -> bool {
        matches!(self, Mood::Off | Mood::SigningIn)
    }
}

/// Everything it depends on. Each is true or not by itself, whatever the others are.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Facts {
    pub on: bool,
    pub signing_in: bool,
    pub connecting: bool,
    pub asking: bool,
    pub stopped: bool,
    pub talking: bool,
    pub yielding: bool,
    pub checking: bool,
    pub busy: bool,
    pub no_microphone: bool,
    pub muted: bool,
}
impl Facts {
    /// Whether the person's voice gets through.
    pub fn hears(&self) -> bool {
        self.on && !self.connecting && !self.muted && !self.no_microphone
    }
    pub fn mood(&self) -> Mood {
        match self {
            f if !f.on && f.signing_in => Mood::SigningIn,
            f if !f.on => Mood::Off,
            f if f.connecting => Mood::Connecting,
            f if f.asking => Mood::YourTurn,
            f if f.stopped => Mood::Stopped,
            f if f.talking && f.hears() => Mood::Listening,
            f if f.yielding => Mood::Paused,
            f if f.checking => Mood::Checking,
            f if f.busy => Mood::Working,
            f if f.no_microphone => Mood::NoMicrophone,
            f if f.muted => Mood::Muted,
            _ => Mood::Listening,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ON: Facts = Facts {
        on: true,
        signing_in: false,
        connecting: false,
        asking: false,
        stopped: false,
        talking: false,
        yielding: false,
        checking: false,
        busy: false,
        no_microphone: false,
        muted: false,
    };

    #[test]
    fn a_task_from_start_to_end() {
        let mut f = ON;
        assert_eq!(f.mood(), Mood::Listening);
        f.busy = true;
        assert_eq!(f.mood(), Mood::Working);
        f.talking = true;
        assert_eq!(f.mood(), Mood::Listening, "it hears them while it works");
        f.talking = false;
        assert_eq!(f.mood(), Mood::Working);
        f.yielding = true;
        assert_eq!(f.mood(), Mood::Paused);
        f.asking = true;
        assert_eq!(f.mood(), Mood::YourTurn);
        (f.asking, f.yielding, f.busy) = (false, false, false);
        assert_eq!(f.mood(), Mood::Listening);
    }

    /// Goes through every combination there is.
    #[test]
    fn it_never_says_something_untrue() {
        for bits in 0..1u32 << 11 {
            let is = |i: u32| bits & (1 << i) != 0;
            let f = Facts {
                on: is(0),
                signing_in: is(1),
                connecting: is(2),
                asking: is(3),
                stopped: is(4),
                talking: is(5),
                yielding: is(6),
                checking: is(7),
                busy: is(8),
                no_microphone: is(9),
                muted: is(10),
            };
            let mood = f.mood();
            assert_eq!(mood.off(), !f.on, "{f:?}");
            if mood == Mood::Listening {
                assert!(f.hears(), "says Listening but hears nothing: {f:?}");
            }
            if mood == Mood::Working {
                assert!(f.busy && !(f.talking && f.hears()), "{f:?}");
            }
            if f.on && !f.connecting && f.asking {
                assert_eq!(mood, Mood::YourTurn, "a question is never hidden: {f:?}");
            }
        }
    }
}
