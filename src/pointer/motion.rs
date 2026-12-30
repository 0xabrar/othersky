//! What the pointer is doing, stepped by a clock. It knows nothing about windows.
use super::flight::{Flight, Moment};
use std::f32::consts::{FRAC_PI_4, TAU};

/// From the middle of the arrow to its tip, in points.
pub const TIP: f32 = 14.;
/// It is there a little before the click, because a frame takes time to reach the screen.
const EARLY: f32 = 0.025;
/// With no time given the click is already over, so this only shows where it went.
const QUICK: f32 = 0.08;
const BEAT: f32 = 0.334;

/// How to draw it at one moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    /// Where it clicks, in desktop pixels.
    pub tip: [f32; 2],
    /// Radians clockwise from rest, which points to the upper left.
    pub turn: f32,
    pub width: f32,
    pub length: f32,
    pub glow: f32,
    /// 0 is gone, 1 is there.
    pub shown: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Doing {
    Flying { flight: Flight, age: f32 },
    Wobbling { spin: f32, age: f32 },
    Resting { age: f32 },
    Following,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Presence {
    Gone,
    Here,
}

#[derive(Clone, Debug)]
pub struct Motion {
    /// Pixels in a point.
    pub unit: f32,
    /// The person asked for less motion.
    pub calm: bool,
    now: Moment,
    doing: Doing,
    presence: Presence,
    shown: f32,
    thinking: bool,
    glow: f32,
}

impl Motion {
    pub fn new() -> Self {
        Self {
            unit: 1.,
            calm: false,
            now: Moment {
                width: 1.,
                length: 1.,
                ..Moment::default()
            },
            doing: Doing::Resting { age: 0. },
            presence: Presence::Gone,
            shown: 0.,
            thinking: false,
            glow: 0.,
        }
    }

    /// Go there in `ms`, from wherever it is and however fast it is moving.
    pub fn target(&mut self, to: [f32; 2], ms: u64) {
        let gone = self.presence == Presence::Gone;
        self.presence = Presence::Here;
        let centre = self.middle(to, 0., 1.);
        if gone {
            // Nobody saw it anywhere else, so it appears where it is needed.
            self.now.centre = centre;
            self.rest();
            return;
        }
        let seconds = if ms == 0 {
            QUICK
        } else {
            (ms as f32 / 1000. - EARLY).max(QUICK)
        };
        let flight = Flight::new(self.now, centre, seconds, self.unit, self.calm);
        self.doing = Doing::Flying { flight, age: 0. };
    }

    /// Be there now. For anything where the path itself matters: dragging, drawing, games.
    pub fn follow(&mut self, at: [f32; 2]) {
        self.presence = Presence::Here;
        self.doing = Doing::Following;
        self.now.velocity = [0.; 2];
        self.now.spin = 0.;
        self.now.centre = self.middle(at, self.now.turn, self.now.length);
    }

    pub fn think(&mut self, on: bool) {
        self.thinking = on;
        if !on && !self.gone() {
            self.glow = 0.;
            self.shown = 1.;
            self.now.centre = match self.doing {
                Doing::Flying { flight, .. } => flight.at(flight.seconds).centre,
                Doing::Following => self.middle(self.tip(), 0., 1.),
                _ => self.now.centre,
            };
            self.rest();
        }
    }

    pub fn leave(&mut self) {
        self.presence = Presence::Gone;
        self.shown = 0.;
        self.glow = 0.;
        self.rest();
    }

    pub fn step(&mut self, dt: f32) -> Pose {
        if self.gone() {
            return self.pose();
        }
        self.shown = (self.shown + dt / 0.06).min(1.);
        let glow = self.thinking as u8 as f32;
        self.glow += (glow - self.glow).clamp(-dt / 0.25, dt / 0.25);
        match &mut self.doing {
            Doing::Flying { flight, age } => {
                *age += dt;
                let (flight, age) = (*flight, *age);
                self.now = flight.at(age);
                if age >= flight.seconds {
                    self.rest();
                    if flight.landing_spin != 0. {
                        self.wobble(flight.landing_spin, age - flight.seconds);
                    }
                }
            }
            Doing::Wobbling { spin, age } => {
                let (spin, age) = (*spin, *age + dt);
                self.wobble(spin, age);
            }
            Doing::Resting { age } => {
                *age += dt;
                if self.thinking && !self.calm && *age >= 1.1 {
                    self.wobble(2.6, 0.);
                }
            }
            Doing::Following => {
                let tip = self.tip();
                let fade = (-dt / 0.03).exp();
                self.now.turn *= fade;
                self.now.width = 1. - (1. - self.now.width) * fade;
                self.now.length = 1. - (1. - self.now.length) * fade;
                if self.now.turn.abs() < 0.004 && (1. - self.now.width).abs() < 0.004 {
                    (self.now.turn, self.now.width, self.now.length) = (0., 1., 1.);
                }
                self.now.centre = self.middle(tip, self.now.turn, self.now.length);
            }
        }
        self.pose()
    }

    pub fn pose(&self) -> Pose {
        Pose {
            tip: self.tip(),
            turn: self.now.turn,
            width: self.now.width,
            length: self.now.length,
            glow: self.glow,
            shown: self.shown,
        }
    }

    /// Seconds until it needs another step. Nothing while it is gone.
    pub fn next(&self) -> Option<f32> {
        let settling = match self.presence {
            Presence::Gone => return None,
            Presence::Here => self.shown < 1.,
        };
        if settling || self.glow != self.thinking as u8 as f32 {
            return Some(0.);
        }
        match self.doing {
            Doing::Flying { .. } | Doing::Wobbling { .. } => Some(0.),
            Doing::Following => (self.now.turn != 0. || self.now.width != 1.).then_some(0.),
            Doing::Resting { age } => (self.thinking && !self.calm).then(|| (1.1 - age).max(0.)),
        }
    }

    pub fn gone(&self) -> bool {
        self.presence == Presence::Gone
    }

    fn rest(&mut self) {
        self.now = Moment {
            centre: self.now.centre,
            width: 1.,
            length: 1.,
            ..Moment::default()
        };
        self.doing = Doing::Resting { age: 0. };
    }

    /// A swing that starts at rest with `spin` and is over after two beats.
    fn wobble(&mut self, spin: f32, age: f32) {
        let left = 1. - age / (2. * BEAT);
        if left <= 0. {
            return self.rest();
        }
        let (sin, cos) = (age * TAU / BEAT).sin_cos();
        let size = spin * BEAT / TAU;
        self.now.turn = size * sin * left * left;
        self.now.spin = spin * cos * left * left - size * sin * left / BEAT;
        self.doing = Doing::Wobbling { spin, age };
    }

    fn reach(&self, turn: f32, length: f32) -> [f32; 2] {
        let (sin, cos) = (turn - FRAC_PI_4).sin_cos();
        let reach = TIP * self.unit * length;
        [sin * reach, -cos * reach]
    }
    fn middle(&self, tip: [f32; 2], turn: f32, length: f32) -> [f32; 2] {
        let [x, y] = self.reach(turn, length);
        [tip[0] - x, tip[1] - y]
    }
    fn tip(&self) -> [f32; 2] {
        let [x, y] = self.reach(self.now.turn, self.now.length);
        [self.now.centre[0] + x, self.now.centre[1] + y]
    }
}
