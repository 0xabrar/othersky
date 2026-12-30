//! Something only the person can allow. One small pill in the type of the answers: a ring that
//! empties while there is time, and what Tab will do. Its tail lies on what it is about, or it
//! has none. When the ring is empty the answer is no.
use crate::{Bus, Msg, answers, c, curtain::Curtain, motion};
use rune::{Color, Cx, El, LineCap, Path, Shape, TextStyle, Tx, col, el, row, text};
use std::{cell::Cell, f32::consts::TAU, time::Instant};

mod words;
pub use words::{Words, words};

/// How long the person has, in seconds.
pub const TIME: f32 = 60.;
/// From the end of the pill to the middle of its ring. The tail hangs under the ring.
pub const TAIL: f32 = 20.;
const TALL: f32 = 38.;
const ROUND: f32 = 13.;
const RING: f32 = 22.;
const LEFT: f32 = TAIL + RING / 2. + 10.;
const RIGHT: f32 = 16.;
/// Between the words and "Tab to allow" beside them, and between lines of different kinds.
const BETWEEN: f32 = 10.;
const UNDER: f32 = 3.;
/// Long questions get longer lines before they get more of them.
const SHORT_LINE: f32 = 380.;
const LONG_LINE: f32 = 560.;
/// Room for its shadow and its tail.
const AROUND: [f32; 2] = [20., 28.];
/// The ring fills up when it comes.
const FILL: f32 = 0.4;
/// A yes shows its tick before it goes.
const TICK: f64 = 0.16;
const PAPER: u32 = 0x0a0b0f;

pub struct Prompt {
    pub words: Words,
    /// The size of its main line.
    pub size: f32,
    pub bus: Bus,
    pub id: String,
    pub origin: [f32; 2],
    pub place: Spot,
    pub shut: bool,
    /// When it came, on its own clock.
    came: Option<f64>,
    down: Option<Instant>,
    /// How much of the ring is left, 0 to 1.
    ring: f32,
    /// It is answered or taken back, and on its way out. True is a yes.
    over: Option<bool>,
    /// When it starts to fade.
    fades: Option<f64>,
    faded: bool,
    calm: Cell<bool>,
}
impl Prompt {
    pub fn new(bus: Bus) -> Self {
        Self {
            words: Words::default(),
            size: 17.,
            bus,
            id: String::new(),
            origin: [0.; 2],
            place: Spot::default(),
            shut: true,
            came: None,
            down: None,
            ring: 0.,
            over: None,
            fades: None,
            faded: false,
            calm: Cell::new(false),
        }
    }
    /// A new question begins, whatever the last one was doing.
    pub fn begin(&mut self) {
        self.down = None;
        (self.came, self.over, self.fades) = (None, None, None);
        (self.ring, self.faded) = (0., false);
    }
    fn release(&mut self, id: &str) {
        if let Some(down) = self.down.take()
            && self.id == id
            && self.over.is_none()
            && !self.shut
        {
            let _ = self.bus.send(Msg::Confirm(id.to_owned(), down));
        }
    }
    /// Stops taking clicks at once, and goes.
    pub fn leave(&mut self, yes: bool, tx: &mut Tx) {
        let fades = tx.clock() + if yes { TICK } else { 0. };
        (self.over, self.fades) = (Some(yes), Some(fades));
        tx.wake_at(fades);
        tx.animated()
    }
}
impl Curtain for Prompt {
    fn shut(&mut self) -> &mut bool {
        &mut self.shut
    }
}

/// How big the pill is, and where its tail comes out.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Spot {
    pub size: [f32; 2],
    /// From its left end to the tail, and whether that is on its lower side.
    pub tail: Option<(f32, bool)>,
}
impl Spot {
    /// A pill of this size at `at`, about a point. The tail shows only if it really reaches.
    pub fn about(size: [f32; 2], at: [f32; 2], point: [f32; 2]) -> Self {
        let x = point[0] - at[0];
        let under = point[1] > at[1] + size[1];
        let clear = under || point[1] < at[1];
        let tail = x.clamp(TAIL, size[0] - TAIL);
        Self {
            size,
            tail: (clear && (tail - x).abs() < 1.).then_some((tail, under)),
        }
    }
}

/// A little smaller than the answers, for the size the person chose for those.
pub fn type_size(answers: f32) -> f32 {
    (answers * 0.85).round().max(15.)
}
fn quiet(size: f32) -> TextStyle {
    answers::style(size - 2.)
}
fn measure(what: &str, style: TextStyle, line: Option<f32>) -> [f32; 2] {
    let (w, h) = rune::text::measure(what, &[], style, line);
    [w.ceil(), h.ceil()]
}
/// How it is laid out: whether all of it is on one line, how long a line may get, and how big it
/// all is.
struct Lay {
    single: bool,
    line: f32,
    size: [f32; 2],
}
fn lay(words: &Words, size: f32) -> Lay {
    let main = answers::style(size);
    let hint = words
        .hint
        .map_or([0.; 2], |hint| measure(hint, quiet(size), None));
    let [w, h] = measure(&words.says, main, None);
    let beside = if words.hint.is_some() {
        BETWEEN + hint[0]
    } else {
        0.
    };
    if !words.says.contains('\n') && w + beside <= SHORT_LINE {
        return Lay {
            single: true,
            line: SHORT_LINE,
            size: [LEFT + w + beside + RIGHT, TALL.max(h + 10.)],
        };
    }
    let long = words.says.chars().count() > 90;
    let line = if long { LONG_LINE } else { SHORT_LINE };
    let says = measure(&words.says, main, Some(line));
    let gap = if words.hint.is_some() { UNDER } else { 0. };
    Lay {
        single: false,
        line,
        size: [
            LEFT + says[0].max(hint[0]) + RIGHT,
            says[1] + gap + hint[1] + 2. * top(size),
        ],
    }
}
/// Over the first line, so that it lies level with the ring.
fn top(size: f32) -> f32 {
    ((TALL - measure("T", answers::style(size), None)[1]) / 2.).max(5.)
}
/// How big the pill is, so it can be placed before it is drawn.
pub fn size(words: &Words, size: f32) -> [f32; 2] {
    lay(words, size).size
}
/// The window around a pill, as `[x, y, width, height]`.
pub fn window([x, y]: [f32; 2], [w, h]: [f32; 2]) -> [f32; 4] {
    let [side, end] = AROUND;
    [x - side, y - end, w + 2. * side, h + 2. * end + 8.]
}

/// The pill and its tail as one line, so its edge runs on around both.
fn outline(spot: Spot) -> String {
    let [w, h] = spot.size;
    let r = ROUND;
    // Out along one side of the tail, round its tip, and back. `way` is where the line is going.
    let tail = |x: f32, y: f32, way: f32| {
        format!(
            "L{} {y} L{} {} Q{x} {} {} {} L{} {y} ",
            x - 7. * way,
            x - 1.4 * way,
            y - 5.8 * way,
            y - 7.2 * way,
            x + 1.4 * way,
            y - 5.8 * way,
            x + 7. * way,
        )
    };
    let [over, under] = match spot.tail {
        Some((x, true)) => [String::new(), tail(x, h, -1.)],
        Some((x, false)) => [tail(x, 0., 1.), String::new()],
        None => [String::new(), String::new()],
    };
    let (right, low) = (w - r, h - r);
    format!(
        "M{r} 0 {over}L{right} 0 A{r} {r} 0 0 1 {w} {r} L{w} {low} A{r} {r} 0 0 1 {right} {h} \
         {under}L{r} {h} A{r} {r} 0 0 1 0 {low} L0 {r} A{r} {r} 0 0 1 {r} 0 Z"
    )
}
/// Empties clockwise from the top. A yes closes it around a tick.
fn ring(left: f32, yes: bool) -> Shape {
    const LINE: f32 = 2.2;
    let arc = |from: f32| {
        Path::arc(
            [RING / 2.; 2],
            (RING - LINE) / 2.,
            (from - 0.25) * TAU,
            0.75 * TAU,
        )
    };
    let shape = Shape::new().stroke_path(&arc(0.), LINE, LineCap::Round, Color::WHITE.alpha(0.24));
    if yes {
        shape
            .stroke_path(&arc(0.), LINE, LineCap::Round, Color::WHITE)
            .stroke([[6.8, 11.4], [9.8, 14.3], [15.2, 8.2]], LINE, Color::WHITE)
    } else if left > 0.004 {
        shape.stroke_path(&arc(1. - left), LINE, LineCap::Round, Color::WHITE)
    } else {
        shape
    }
}

/// Runs the ring, and sees the pill out.
pub fn poll(p: &mut Prompt, t: f64, tx: &mut Tx) -> bool {
    if p.shut {
        return false;
    }
    if p.over.is_some() {
        let Some(fades) = p.fades else { return false };
        // It is out of sight by then, and its window can go.
        let gone = fades + 0.16;
        if t >= gone {
            p.fades = None;
            let _ = p.bus.send(Msg::Gone);
            return false;
        }
        tx.wake_at(if t < fades { fades } else { gone });
        let fading = t >= fades && !p.faded;
        if fading {
            p.faded = true;
            tx.animated()
        }
        return fading;
    }
    let since = (t - *p.came.get_or_insert(t)) as f32;
    let left = (1. - since / TIME).clamp(0., 1.);
    let coming = since < FILL && !p.calm.get();
    p.ring = if coming {
        left * (1. - (1. - since / FILL).powi(3))
    } else {
        left
    };
    // The end of the ring moves about a pixel a second.
    tx.wake_at(t + if coming { 1. / 60. } else { 0.25 });
    true
}

pub fn view(p: &Prompt, cx: &mut Cx<Prompt>) -> El {
    p.calm.set(cx.is_reduced_motion());
    let root = el().w_full().h_full();
    if p.shut || p.faded {
        return root;
    }
    let lay = lay(&p.words, p.size);
    let [w, h] = p.place.size;
    let aside = |what: String| {
        text(what)
            .font(quiet(p.size))
            .color(Color::WHITE.alpha(0.66))
    };
    let main = text(p.words.says.clone())
        .font(answers::style(p.size))
        .color(Color::WHITE);
    let hint = p.words.hint.map(|hint| aside(hint.into()));
    let says = if lay.single {
        row()
            .h(h)
            .center_y()
            .gap(BETWEEN)
            .child(main)
            .children(hint)
    } else {
        col()
            .py(top(p.size))
            .gap(UNDER)
            .child(main.max_w(lay.line).wrap())
            .children(hint)
    };
    let edge = outline(p.place);
    let clock = el()
        .key("ring")
        .absolute(TAIL - RING / 2., (TALL.min(h) - RING) / 2.)
        .size(RING, RING)
        .shape(ring(p.ring, p.over == Some(true)));
    // It grows out of what it is about.
    let from = match p.place.tail {
        Some((x, under)) => [x / w, if under { 1. } else { 0. }],
        None => [0.5; 2],
    };
    let mut pill = motion::ask(
        motion::give(motion::still(el()), 0.98),
        from,
        p.over.is_some(),
    )
    .key(format!("ask-{}", p.id))
    .role("button")
    .label(p.words.says.clone())
    .absolute(AROUND[0], AROUND[1])
    .size(w, h)
    .radius(ROUND)
    .shadow(6., 18., Color::BLACK.alpha(0.26))
    .shape(
        Shape::new()
            .stroke_svg(&edge, 2., LineCap::Round, Color::WHITE.alpha(0.2))
            .fill_svg(&edge, c(PAPER)),
    )
    .on_layout(|p: &mut Prompt, [x, y, w, h]| {
        let _ = p.bus.send(Msg::Shown(
            p.id.clone(),
            [x + p.origin[0], y + p.origin[1], w, h],
        ));
    });
    if p.over.is_none() {
        let id = p.id.clone();
        pill = pill
            .hit()
            .child(
                el().key("lit")
                    .pin(Some(0.), Some(0.), Some(0.), Some(0.))
                    .radius(ROUND)
                    .hover(Color::WHITE.alpha(0.08)),
            )
            .focusable(false)
            .on_press_within(|p: &mut Prompt| p.down = Some(Instant::now()))
            .on_press(move |p: &mut Prompt| p.release(&id))
    }
    root.child(pill.child(clock).child(says.absolute(LEFT, 0.)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::place::{Screen, near};

    #[test]
    fn a_drag_ending_on_the_pill_and_a_late_release_cannot_approve() {
        let (bus, rx) = std::sync::mpsc::channel();
        let mut p = Prompt::new(bus);
        p.shut = false;
        p.id = "a".into();
        p.release("a");
        p.down = Some(Instant::now());
        p.begin();
        p.id = "b".into();
        p.release("a");
        p.release("b");
        assert!(rx.try_recv().is_err());
        p.down = Some(Instant::now());
        p.release("b");
        p.release("b");
        assert!(matches!(rx.try_recv(), Ok(Msg::Confirm(id, _)) if id == "b"));
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn a_tail_always_lies_on_the_point_and_never_guesses() {
        let screens = [Screen {
            id: String::new(),
            area: [0., 0., 1920., 1080.],
        }];
        let size = [220., 38.];
        for point in [
            [600., 500.],
            [30., 500.],
            [1890., 500.],
            [600., 20.],
            [1890., 1070.],
        ] {
            let at = near(point, size, &screens);
            let (x, under) = Spot::about(size, at, point).tail.expect("in reach");
            assert_eq!(at[0] + x, point[0]);
            assert_eq!(under, at[1] < point[1]);
        }
        // Right at the edge it cannot reach, so there is none.
        let at = near([2., 500.], size, &screens);
        assert_eq!(Spot::about(size, at, [2., 500.]).tail, None);
    }

    #[test]
    fn a_short_question_is_one_small_line_and_a_long_one_stays_whole() {
        let plain = |says: String| Words {
            says,
            ..Words::default()
        };
        let [w, h] = size(&plain("Tab to send this email".into()), 17.);
        assert_eq!(h, TALL);
        assert!(w < 260., "{w}");
        let [w, h] = size(&plain("Pay the outstanding invoice ".repeat(12)), 17.);
        assert!(w <= LEFT + LONG_LINE + RIGHT && h > 100., "{w} {h}");
    }
}
