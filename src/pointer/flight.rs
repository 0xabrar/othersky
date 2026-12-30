//! One move from here to there, as a closed curve of time. Because nothing is simulated, it ends
//! exactly on its target at exactly its duration, however few frames were drawn on the way.
//! The numbers come from measuring published recordings of ChatGPT's pointer.
use std::f32::consts::{PI, TAU};

/// How wide the arrow is, in points.
pub const WIDTH: f32 = 24.;
/// The narrowest it gets, as a share of its width.
const NARROW: f32 = 0.68;
/// Points a second at which it is narrowest.
const FAST: f32 = 6000.;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Moment {
    /// The middle of the arrow. It turns around this, not around its tip.
    pub centre: [f32; 2],
    pub velocity: [f32; 2],
    /// Radians clockwise from rest.
    pub turn: f32,
    pub spin: f32,
    pub width: f32,
    pub length: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Style {
    /// Bowed, steered, a little too far and back.
    Glide,
    /// Too short to steer, so it hops.
    Hop,
    /// Reduced motion: there and nothing else.
    Straight,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Flight {
    from: Moment,
    way: [f32; 2],
    distance: f32,
    /// How far it swings to the traveller's right, and how high it hops.
    bow: f32,
    hop: f32,
    /// How hard it runs past its target. 9 is 4% too far.
    rush: f32,
    /// Where it points on the way, and the full turn nearest to that, where it ends.
    heading: f32,
    upright: f32,
    style: Style,
    unit: f32,
    pub seconds: f32,
    /// Turning speed left over at the end, which becomes the wobble.
    pub landing_spin: f32,
}

fn smooth(from: f32, to: f32, v: f32) -> f32 {
    let t = ((v - from) / (to - from)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}
fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

impl Flight {
    /// `unit` is how many pixels a point covers.
    pub fn new(from: Moment, to: [f32; 2], seconds: f32, unit: f32, calm: bool) -> Self {
        let way = [to[0] - from.centre[0], to[1] - from.centre[1]];
        let distance = way[0].hypot(way[1]);
        let style = if calm {
            Style::Straight
        } else if distance < 3. * WIDTH * unit {
            Style::Hop
        } else {
            Style::Glide
        };
        let mut flight = Self {
            from,
            way,
            distance,
            bow: 0.,
            hop: 0.,
            rush: 0.,
            heading: 0.,
            upright: 0.,
            style,
            unit,
            seconds,
            landing_spin: 0.,
        };
        match style {
            Style::Straight => {}
            Style::Hop => {
                flight.seconds = seconds.min(0.16);
                flight.hop = 0.22 * distance.min(WIDTH * unit);
                flight.landing_spin = 0.8 * smooth(1., 12., distance / unit);
            }
            Style::Glide => {
                // It bows upwards, the way a hand swings from the wrist.
                let side = if way[0] > 0. { -1. } else { 1. };
                flight.bow = side * (0.08 * distance).min(70. * unit);
                flight.rush = mix(9., 7.5, smooth(500., 1600., distance / unit));
                // At rest it points to the upper left. Turn the short way there and back, and only
                // partly on a short trip, where a whole turn looks frantic.
                let course = way[1].atan2(way[0]) + 0.75 * PI;
                let short = |a: f32| a - TAU * (a / TAU).round();
                let steer = mix(0.3, 1., smooth(3. * WIDTH, 11. * WIDTH, distance / unit));
                flight.heading = from.turn + steer * short(course - from.turn);
                flight.upright = TAU * (flight.heading / TAU).round();
                let force = (distance / unit / 350.).clamp(0.35, 1.);
                flight.landing_spin = 3.6 * force * (flight.upright - flight.heading).signum();
            }
        }
        flight
    }

    pub fn at(&self, age: f32) -> Moment {
        const STEP: f32 = 0.001;
        let t = (age / self.seconds).clamp(0., 1.);
        let (centre, turn) = self.place(t);
        let a = (t - STEP / 2.).clamp(0., 1. - STEP);
        let ((c0, t0), (c1, t1)) = (self.place(a), self.place(a + STEP));
        let dt = STEP * self.seconds;
        let velocity = [(c1[0] - c0[0]) / dt, (c1[1] - c0[1]) / dt];
        let speed = velocity[0].hypot(velocity[1]) / self.unit;
        let (narrow, squash) = match self.style {
            Style::Straight => (0., 0.),
            Style::Hop => (1. - NARROW, 0.1 * lift(t)),
            Style::Glide => (1. - NARROW, 0.),
        };
        Moment {
            centre,
            velocity,
            turn,
            spin: (t1 - t0) / dt,
            width: 1. - narrow * smooth(0., FAST, speed),
            length: 1. - squash - (1. - self.from.length) * (1. - t).powi(3),
        }
    }

    fn place(&self, t: f32) -> ([f32; 2], f32) {
        let left = 1. - t;
        // Speed and spin it already had fade out along the way.
        let carried = t * left.powi(3) * self.seconds;
        let mut centre: [f32; 2] = std::array::from_fn(|i| {
            self.from.centre[i] + self.way[i] * self.progress(t) + self.from.velocity[i] * carried
        });
        let steer = smooth(0., 0.25, t);
        let turn = match self.style {
            Style::Straight => 0.,
            Style::Hop => {
                centre[1] -= self.hop * lift(t);
                self.from.turn * left * left + self.from.spin * carried
            }
            Style::Glide => {
                let swing = self.bow * t * t * left.powi(3) / 0.03456;
                centre[0] -= self.way[1] / self.distance * swing;
                centre[1] += self.way[0] / self.distance * swing;
                // The nose follows the bow, out and back in.
                let lean = 0.45 * self.bow.signum() * (1. - 2.4 * t);
                let ahead = mix(self.from.turn, self.heading + lean, steer);
                mix(ahead, self.upright, smooth(0.4, 1., t)) + self.from.spin * carried
            }
        };
        (
            centre,
            turn - self.landing_spin * self.seconds * left * t.powi(3),
        )
    }

    /// 0 to 1, soft at both ends, fastest a third of the way in.
    fn progress(&self, t: f32) -> f32 {
        1. - (1. - t).powi(3) * (1. + 3. * t - self.rush * t * t)
    }
}

fn lift(t: f32) -> f32 {
    16. * (t * (1. - t)).powi(2)
}
