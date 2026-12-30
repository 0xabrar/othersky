//! What Skydive can ask for, after `othersky-wire` has checked it.
use std::time::Duration;

/// One axis of a point: a picture pixel, a step from the current place, or unchanged.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Axis {
    #[default]
    Stay,
    At(f32),
    By(f32),
}
pub type Spot = [Axis; 2];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Button {
    #[default]
    Left,
    Middle,
    Right,
}

/// Something that can be held down. Key names are the ones in the audit's key vocabulary.
#[derive(Clone, Debug, PartialEq)]
pub enum Held {
    Button(Button, Spot),
    Key(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Move(Spot),
    Click {
        at: Spot,
        button: Button,
        times: u8,
    },
    /// No `to` means press and stay down until a later release.
    Drag {
        from: Spot,
        to: Option<Spot>,
        button: Button,
    },
    Hold(Held),
    /// Nothing named releases everything.
    Release(Option<Held>),
    Type(String),
    Press(String),
    /// A named shortcut such as `spotlight`.
    Shortcut(String),
    Chord(Vec<String>),
    /// Notches, positive to the right and down.
    Scroll {
        at: Spot,
        right: i32,
        down: i32,
    },
    Wait(Duration),
}

/// A colour with alpha, 0 to 1.
pub type Rgba = [f32; 4];

/// A point in a drawing. A step is measured from the last point the same tool drew.
pub type InkPoint = [Axis; 2];

#[derive(Clone, Debug, PartialEq)]
pub enum Draw {
    /// An answer or a label. `size` and `colour` are what was asked for. Without them the
    /// person's own reply size and the usual look apply.
    Text {
        text: String,
        at: Option<Spot>,
        /// Sits on the thing it names, and does not replace the current answer.
        label: bool,
        size: Option<f32>,
        colour: Option<Rgba>,
    },
    Stroke {
        /// 1 to 7. Each pen remembers where it stopped.
        pen: u8,
        points: Vec<InkPoint>,
        size: Option<f32>,
        colour: Option<Rgba>,
    },
    Erase {
        points: Vec<InkPoint>,
        size: Option<f32>,
    },
    /// The colour behind an answer: the one that is there, or with `ahead` those drawn from now on.
    /// Without a colour, what is there stays as it is and what comes looks as usual.
    Backing {
        colour: Option<Rgba>,
        ahead: bool,
    },
    Shape {
        /// A shape with the same id replaces the earlier one.
        id: Option<String>,
        shape: Shape,
        colour: Option<Rgba>,
        width: f32,
        label: Option<String>,
    },
    Clear,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    Box([f32; 4]),
    Filled([f32; 4]),
    Platter([f32; 4]),
    Line(Vec<[f32; 2]>),
    Circle {
        centre: [f32; 2],
        radius: f32,
    },
    Arc {
        centre: [f32; 2],
        radius: f32,
        from: f32,
        to: f32,
    },
    Text {
        at: [f32; 2],
        text: String,
        size: f32,
    },
}

/// A yes or no that only the person can give. Silence means no.
#[derive(Clone, Debug, PartialEq)]
pub struct Question {
    pub id: String,
    pub title: String,
    pub detail: String,
    /// The picture pixel it is about, when Skydive says so.
    pub about: Option<[f32; 2]>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Request {
    Act(Action),
    Draw(Draw),
    Ask(Question),
    CancelAsk(Option<String>),
    /// Asks the engine to end the session.
    Hangup,
    /// Known, and nothing to do.
    Nothing,
}

/// A request and the id its result must carry.
#[derive(Clone, Debug, PartialEq)]
pub struct Command {
    pub id: String,
    pub request: Request,
}
