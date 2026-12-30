use crate::{
    At, Bus, Msg, c, clicked,
    icons::*,
    motion,
    place::{BUTTONS, FIELD, GAP, PAD, PILL, Room, SKY, WINDOW, YOUR_TURN},
    state::Mood,
};
use othersky_desktops::Quirks;
use rune::{
    Anim, Color, Cx, Drag, El, ElementShader, Phase, ShaderSpec, ShaderUniforms, TextStyle,
    Transition, Tx, el, icon, row, text,
};
use std::{cell::Cell, f32::consts::PI};

pub const WIDTH: f32 = WINDOW[0];
pub const HEIGHT: f32 = WINDOW[1];
/// The glow and rings need room around the 44 px sky.
const AIR: f32 = 72.;
const BUTTON: f32 = 30.;
const LONGEST_TASK: f32 = 216.;
const NAVY: u32 = 0x121b2c;
/// Between a round end and the only thing in it.
pub const ENDS: f32 = 20.;
const QUIT: &str = "Quit Othersky";

/// The width of the words holds within a kind, and starts again with the next.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Off,
    SigningIn,
    On,
}
impl Kind {
    fn of(mood: Mood) -> Self {
        match mood {
            Mood::Off => Kind::Off,
            Mood::SigningIn => Kind::SigningIn,
            _ => Kind::On,
        }
    }
}

/// What the pointer can be on.
#[derive(Clone, Copy)]
enum Part {
    Sky,
    /// Between the sky and the pill.
    Bridge,
    Pill,
}

/// What the pointer is doing to the sky.
#[derive(Clone, Copy, PartialEq)]
enum Grip {
    Free,
    /// Held but not moved yet. Letting go is a click, unless taking hold already did something:
    /// it closes the typing field and takes back a right-click.
    Held {
        done: bool,
    },
    Dragging,
}

pub struct Sky {
    pub bus: Bus,
    pub quirks: &'static Quirks,
    pub mood: Mood,
    /// Whether the person's voice gets through.
    pub hears: bool,
    pub task: String,
    pub muted: bool,
    /// Where the pill may go. Set it when the sky has come to rest.
    pub room: Room,
    pub typing: bool,
    pub input: Option<crate::panel::Entry>,
    pub focused: bool,
    pub settings: bool,
    /// Show the words and buttons as if the pointer were here.
    pub reveal: bool,
    /// Land the next change at once: a shortcut, or turning on and off.
    pub snap: bool,
    /// The person's voice, 0 to 1.
    pub voice: f32,
    /// Skydive's voice, 0 to 1.
    pub speaking: f32,
    /// Goes up by one for each new note.
    pub notes: u64,
    pub shader: ShaderSpec,
    pub drag_image: Option<DragImage>,
    pub carrying: bool,
    /// The parts the pointer is on. Rune tells of a pointer anywhere in the window, which is much
    /// larger than what can be seen, so each part speaks for itself.
    on: [bool; 3],
    /// The pill waits this long for a pointer that has left, on the sky's clock. There is a gap
    /// between the sky and the pill, and a slow hand takes a while to cross it.
    stays: Option<f64>,
    /// When what is in the pill came, on the sky's clock.
    opened: f64,
    grip: Grip,
    /// A right-click asked to quit, so the pill offers that.
    quitting: bool,
    /// How wide the words are drawn, and for what kind of state.
    slot: Cell<(f32, Kind)>,
    air: Air,
    /// The system asks for less motion. Only the view is told, and only `poll` needs it.
    calm: Cell<bool>,
}
impl Sky {
    pub fn new(bus: Bus, quirks: &'static Quirks) -> Self {
        Self {
            bus,
            quirks,
            mood: Mood::Off,
            hears: false,
            task: String::new(),
            muted: false,
            room: Room::default(),
            typing: false,
            input: None,
            focused: false,
            settings: false,
            reveal: false,
            snap: true,
            voice: 0.,
            speaking: 0.,
            notes: 0,
            drag_image: None,
            carrying: false,
            shader: ShaderSpec::new(include_str!("sky.wgsl")),
            on: [false; 3],
            stays: None,
            opened: 0.,
            grip: Grip::Free,
            quitting: false,
            slot: Cell::new((0., Kind::Off)),
            air: Air::new(),
            calm: Cell::new(false),
        }
    }
    fn aim(&self) -> Aim {
        let mood = self.mood;
        Aim {
            mood,
            // Moving with a voice it does not hear would be a lie.
            voice: if self.hears { self.voice } else { 0. },
            speaking: if mood.off() { 0. } else { self.speaking },
            notes: self.notes,
            calm: self.calm.get(),
        }
    }
    fn touched(&self) -> bool {
        self.on.contains(&true)
    }
    /// The buttons are there.
    fn open(&self) -> bool {
        self.touched() || self.stays.is_some() || self.typing || self.settings || self.reveal
    }
    fn send(&self, msg: Msg) {
        let _ = self.bus.send(msg);
    }
}

/// A voice for the demo, the same as in the design.
pub fn level(t: f32) -> f32 {
    (t * 1.25).sin().max(0.) * (0.4 + 0.6 * ((t * 6.7).sin() * (t * 3.9).sin()).abs())
}

/// Moves the sky. It asks for the next frame only while there is something to see, so an off
/// sky draws nothing and a quiet one little.
pub fn poll(s: &mut Sky, t: f64, tx: &mut Tx) -> bool {
    let mut changed = false;
    if let Some(end) = s.stays {
        if t >= end {
            s.stays = None;
            s.quitting = false;
            changed = true;
            tx.animated();
        } else {
            tx.wake_at(end);
        }
    }
    let aim = s.aim();
    let Some(step) = s.air.pace(&aim) else {
        s.air.last = t;
        return changed;
    };
    if t + 0.004 < s.air.last + step {
        tx.wake_at(s.air.last + step);
        return changed;
    }
    // After a rest the first step is a normal one, not the whole rest.
    let dt = (t - s.air.last).min(0.1) as f32;
    s.air.last = t;
    s.air.step(&aim, dt);
    if s.carrying {
        s.snapshot();
    }
    if let Some(step) = s.air.pace(&aim) {
        tx.wake_at(t + step);
    }
    true
}

/// What the air should be moving towards.
struct Aim {
    mood: Mood,
    voice: f32,
    speaking: f32,
    notes: u64,
    calm: bool,
}
impl Aim {
    /// Blue means it hears the person, so nothing else is blue.
    fn colours(&self) -> [f32; 4] {
        match self.mood {
            Mood::Listening | Mood::Stopped => [1., 0., 0., 0.],
            Mood::Working | Mood::Checking | Mood::Paused => [0., 1., 0., 0.],
            Mood::YourTurn => [0., 0., 1., 0.],
            Mood::Off | Mood::SigningIn | Mood::Connecting | Mood::Muted | Mood::NoMicrophone => {
                [0., 0., 0., 1.]
            }
        }
    }
    fn night(&self) -> f32 {
        match self.mood {
            Mood::Off | Mood::SigningIn => 1.,
            Mood::Connecting => 0.66,
            _ => 0.,
        }
    }
    fn speech(&self) -> f32 {
        if self.speaking > 0.02 {
            0.35 + 0.65 * self.speaking.min(1.)
        } else {
            0.
        }
    }
    /// Clouds a second. Busy when it is, and nearly still when it waits for the person.
    fn wind(&self) -> f32 {
        match self.mood {
            Mood::Working | Mood::Checking | Mood::Connecting => 1.25,
            Mood::Paused => 0.05,
            _ => 0.16 + 0.3 * self.voice,
        }
    }
    fn breathes(&self) -> bool {
        matches!(
            self.mood,
            Mood::Working | Mood::Checking | Mood::Connecting | Mood::YourTurn
        )
    }
}

/// Everything that moves inside the sky.
struct Air {
    colours: [f32; 4],
    night: f32,
    voice: f32,
    speech: f32,
    clouds: f32,
    /// A ring on its way out, 0 to 1.
    ring: Option<f32>,
    notes: u64,
    /// It is day, so it hears the person.
    awake: bool,
    breath: f32,
    last: f64,
}
/// A step towards `to` that takes the same time at any frame rate. `time` is in seconds.
pub fn ease(from: &mut f32, to: f32, dt: f32, time: f32) {
    *from += (to - *from) * (1. - (-dt / time).exp());
    if (to - *from).abs() < 0.002 {
        *from = to
    }
}
impl Air {
    const RING: f32 = 1.1;
    const LIVELY: f64 = 1. / 30.;
    /// Silent clouds drift about a pixel a second, so more frames would not be seen.
    const QUIET: f64 = 1. / 12.;

    fn new() -> Self {
        Self {
            colours: [0., 0., 0., 1.],
            night: 1.,
            voice: 0.,
            speech: 0.,
            clouds: 6.,
            ring: None,
            notes: 0,
            awake: false,
            breath: 0.,
            last: 0.,
        }
    }
    /// How long the picture may stay as it is, or nothing when it is at rest.
    fn pace(&self, aim: &Aim) -> Option<f64> {
        let settling = self.colours != aim.colours() && !aim.mood.off()
            || self.night != aim.night()
            || self.voice != aim.voice
            || self.speech != aim.speech()
            || self.ring.is_some()
            || self.notes != aim.notes;
        if settling || aim.voice > 0. || aim.breathes() && !aim.calm {
            Some(Self::LIVELY)
        } else if aim.mood.off() || aim.calm {
            None
        } else {
            Some(Self::QUIET)
        }
    }
    fn step(&mut self, aim: &Aim, dt: f32) {
        // Colours change at once when less motion is wanted.
        let over = |time: f32| if aim.calm { 1e-6 } else { time };
        // An off sky keeps its last colours under the night, so dusk falls on what was there.
        if !aim.mood.off() {
            for (now, to) in self.colours.iter_mut().zip(aim.colours()) {
                ease(now, to, dt, over(0.14))
            }
        }
        // Night falls fast. Day comes slowly enough to be seen, with a swell and a ring.
        let dawn = aim.night() < self.night;
        ease(
            &mut self.night,
            aim.night(),
            dt,
            over(if dawn { 0.16 } else { 0.083 }),
        );
        let woke = !self.awake && aim.night() == 0.;
        self.awake = aim.night() == 0.;
        let rising = aim.voice > self.voice;
        ease(
            &mut self.voice,
            aim.voice,
            dt,
            if rising { 0.04 } else { 0.14 },
        );
        let answered = self.notes != aim.notes;
        self.notes = aim.notes;
        if woke {
            self.speech = 1.
        } else if answered && !aim.mood.off() {
            self.speech = self.speech.max(0.7)
        }
        let rising = aim.speech() > self.speech;
        ease(
            &mut self.speech,
            aim.speech(),
            dt,
            if rising { 0.07 } else { 0.17 },
        );
        if aim.calm || aim.mood.off() {
            self.ring = None;
            return;
        }
        let calling = woke || answered || aim.speaking > 0.02;
        // A ring always finishes its way out, so nothing disappears half way.
        self.ring = match self.ring.map(|r| r + dt / Self::RING) {
            Some(r) if r < 1. => Some(r),
            Some(r) if calling => Some(r.fract()),
            Some(_) => None,
            None => calling.then_some(0.),
        };
        self.clouds += dt * aim.wind();
        self.breath += dt;
    }
    fn uniforms(&self, aim: &Aim) -> ShaderUniforms {
        let t = self.breath;
        let breath = match aim.mood {
            _ if aim.calm => 0.,
            Mood::Working | Mood::Checking => 0.16 + 0.10 * (t * 2.2).sin(),
            Mood::YourTurn => 0.22 + 0.18 * (t * 3.).sin(),
            _ => 0.,
        };
        // The cloud is only drawn for a night between 0 and 1.
        let night = match aim.mood {
            Mood::Connecting if !aim.calm => (self.night + 0.12 * (t * PI).sin()).clamp(0., 1.),
            _ => self.night,
        };
        ShaderUniforms::new()
            .vec4(self.colours)
            .vec4([self.clouds, self.voice.max(breath), night, self.speech])
            .vec4([
                self.ring.unwrap_or(-1.),
                if aim.calm { 0. } else { 1. },
                0.,
                0.,
            ])
    }
}

fn words(mood: Mood, task: &str) -> &str {
    match mood {
        Mood::Off => "Off",
        Mood::SigningIn => "Finish in your browser",
        Mood::Connecting => "Connecting",
        Mood::Listening => "Listening",
        Mood::Muted => "Muted",
        Mood::NoMicrophone => "No mic",
        Mood::Working if task.is_empty() => "Working",
        Mood::Working => task,
        Mood::Checking => "Checking it’s safe",
        Mood::Paused => "Paused",
        Mood::Stopped => "Stopped",
        Mood::YourTurn => "Your turn",
    }
}
pub const WORDS: TextStyle = TextStyle::new(16., 560.);
fn width_of(word: &str) -> f32 {
    rune::text::measure(word, &[], WORDS, None).0.ceil()
}
/// The short words share one width, so going from one to the next moves nothing beside them.
fn natural(mood: Mood, task: &str) -> f32 {
    let own = width_of(words(mood, task));
    if mood.off() {
        return own;
    }
    [
        Mood::Listening,
        Mood::Muted,
        Mood::Working,
        Mood::Connecting,
        Mood::Paused,
        Mood::Stopped,
    ]
    .into_iter()
    .map(|short| width_of(words(short, "")))
    .fold(own, f32::max)
    .min(LONGEST_TASK)
}
impl Sky {
    /// How wide the words are now. While the buttons are there the width holds, whatever the
    /// words become, so a button never moves away from the pointer. It settles once they go.
    fn words_width(&self, mood: Mood) -> f32 {
        let (held, kind) = self.slot.get();
        if self.open() && kind == Kind::of(mood) && held > 0. {
            return held;
        }
        let width = natural(mood, &self.task);
        self.slot.set((width, Kind::of(mood)));
        width
    }
}

fn button(name: &'static str, face: El, msg: fn(At) -> Msg) -> El {
    motion::give(el(), 0.94)
        .key(name)
        .label(name)
        .hit()
        .size(BUTTON, BUTTON)
        .center()
        .radius(BUTTON / 2.)
        .hover(Color::WHITE.alpha(0.15))
        .on_press(move |s: &mut Sky, tx: &mut Tx| {
            // The click took the caret out of the typing field.
            if s.typing {
                tx.focus("entry", false)
            }
            // The words glide aside for the buttons. A click meant for the words can land on a
            // button that was not there when the hand set off.
            let just_came = tx.clock() - s.opened < 0.25;
            s.send(if just_came && !s.mood.off() {
                Msg::Type
            } else {
                msg(clicked(tx))
            })
        })
        .child(face)
}
fn buttons(mood: Mood, muted: bool) -> Vec<El> {
    let face = |i| icon(i, 18.).color(Color::WHITE);
    let mut all = Vec::new();
    match mood {
        Mood::Off | Mood::SigningIn | Mood::NoMicrophone => {}
        _ if muted => all.push(button("Unmute", face(&OFF), |_| Msg::Mute).key("Mute")),
        _ => all.push(button("Mute", face(&MIC), |_| Msg::Mute)),
    }
    all.push(button("Settings", face(&SET), |_| Msg::Panel));
    all.push(if mood.off() {
        button("Turn on", face(&POWER), Msg::Power).fill(Color::WHITE.alpha(0.15))
    } else {
        let square = el().size(10., 10.).radius(2.5).fill(c(NAVY));
        button("Turn off", square, Msg::Power)
            .fill(Color::WHITE)
            .hover(c(0xffd9d2))
    });
    all
}

/// The pointer on any part opens the pill, and keeps it open on its way to the next.
fn touch(part: Part, el: El) -> El {
    el.on_hover_change(move |s: &mut Sky, on, tx| {
        let (was, there) = (s.touched(), s.open());
        s.on[part as usize] = on;
        s.snap = false;
        if s.touched() {
            s.stays = None;
            if !there {
                s.opened = tx.clock()
            }
        } else if was {
            let end = tx.clock() + if s.quitting { 0.6 } else { 0.3 };
            s.stays = Some(end);
            tx.wake_at(end)
        }
    })
}
/// Dragging and clicking the sky, or the words beside it.
fn grip(part: El) -> El {
    part.hit().on_drag(|s: &mut Sky, d, tx| {
        let before = (s.grip, s.quitting);
        s.follow(d);
        match (before.0, s.grip) {
            // The pill gives way to a drag and comes back after it.
            (Grip::Held { .. }, Grip::Dragging) | (Grip::Dragging, Grip::Free) => tx.animated(),
            _ if before.1 != s.quitting => tx.animated(),
            _ => tx.live_only(),
        }
    })
}
impl Sky {
    /// Escape takes back a right-click.
    pub fn never_mind(&mut self, tx: &mut Tx) {
        if std::mem::take(&mut self.quitting) {
            self.snap = false;
            tx.animated()
        } else {
            tx.live_only()
        }
    }
    fn follow(&mut self, d: &mut Drag) {
        const SLACK: f32 = 5.;
        match (d.phase, self.grip) {
            (Phase::Down, _) => {
                self.grip = Grip::Held {
                    done: std::mem::take(&mut self.quitting) || self.typing,
                };
                // Paint the preview under the sky before the first drag frame.
                self.snapshot();
                self.send(Msg::Grab(d.window_point()));
            }
            (Phase::Move, Grip::Held { .. }) if d.dx.hypot(d.dy) < SLACK => {}
            (Phase::Move, _) => {
                self.carrying = self.drag_image.is_some();
                self.grip = Grip::Dragging;
                self.send(Msg::Drag(false, d.window_point()));
            }
            (Phase::Up, Grip::Dragging) => {
                self.grip = Grip::Free;
                self.send(Msg::Drag(true, d.window_point()));
            }
            (Phase::Up, Grip::Held { done }) => {
                self.grip = Grip::Free;
                if let Some(image) = &self.drag_image {
                    clear_preview(image);
                }
                if done || d.cancelled() {
                } else if self.mood.off() {
                    self.send(Msg::Power(None))
                } else {
                    self.send(Msg::Type)
                }
            }
            (Phase::Up, Grip::Free) => {}
        }
    }
}

const MIDDLE: [f32; 2] = [WINDOW[0] / 2., WINDOW[1] / 2.];
/// The top of something this tall that opens by the sky, on the side the pill is on.
fn beside(s: &Sky, height: f32) -> f32 {
    if s.room.above {
        MIDDLE[1] - SKY / 2. - GAP - height
    } else {
        MIDDLE[1] + SKY / 2. + GAP
    }
}

/// What everything by the sky is made of.
pub fn surface(el: El, radius: f32) -> El {
    el.radius(radius)
        .fill(c(NAVY))
        .shadow(3., 8., Color::BLACK.alpha(0.30))
}

/// The words, and the buttons that join them. The buttons lie in their place all the time,
/// covered and uncovered by the right end of the pill.
fn says(s: &Sky, mood: Mood) -> El {
    let open = s.open();
    let mut inside = grip(row())
        .key("inside")
        // Two texts fading over each other cannot be read.
        .transition(Transition::none())
        .instant_changes()
        .h(PILL)
        .center_y()
        .child(el().size(PAD, PILL));
    if !s.typing || mood == Mood::YourTurn {
        let width = if s.typing {
            YOUR_TURN
        } else {
            s.words_width(mood)
        };
        let word = text(words(mood, &s.task).to_string())
            .font(WORDS)
            .color(Color::WHITE)
            .max_w(width)
            .truncate();
        let slot = row().w(width);
        inside = inside.child(if s.typing {
            slot.child(word)
        } else {
            slot.justify_center().child(word)
        });
    }
    if s.typing {
        let mut slot = el().size(FIELD, PILL);
        if let Some(input) = &s.input {
            slot = slot.child(
                el().absolute(0., 3.)
                    .size(196., PILL - 6.)
                    .child(input.view(|s: &mut Sky| s.input.as_mut().unwrap())),
            );
        }
        inside = inside.child(slot);
    }
    let controls = buttons(mood, s.muted);
    let room = BUTTONS - (3 - controls.len()) as f32 * (BUTTON + 3.);
    let controls = row()
        .gap(3.)
        .absolute(PAD, (PILL - BUTTON) / 2.)
        .children(controls);
    // When the field opens before them the buttons glide aside, so they are never gone.
    let mut slot = el()
        .key("buttons")
        .size(if open { room } else { PAD }, PILL)
        .child(controls);
    if !s.snap {
        slot = slot.animated_changes().frame_motion(motion::EDGE)
    }
    inside.child(slot)
}

/// One pill under the sky, whatever is in it. Its ends move and carry what is in it with them.
fn pill(s: &Sky, mood: Mood) -> El {
    let dragging = s.grip == Grip::Dragging;
    let shown = !dragging && (s.open() || s.quitting || mood != Mood::Off);
    let inside = if s.quitting { quit() } else { says(s, mood) };
    let mut pill = surface(touch(Part::Pill, el()), PILL / 2.)
        .key("pill")
        .hit()
        .h(PILL)
        .clip_rounded(PILL / 2.)
        .opacity(if shown { 1. } else { 0. })
        .child(inside);
    if !s.snap {
        pill = pill
            .animated_changes()
            .frame_motion(motion::EDGE)
            .opacity_motion(match (shown, dragging) {
                (true, _) => Anim::from(motion::PILL_IN),
                (_, true) => motion::PILL_DRAG.into(),
                _ => motion::PILL_OUT.into(),
            });
    }
    let [left, right] = s.room.reach();
    centred(left, right, pill)
        .absolute(MIDDLE[0] - left, beside(s, PILL))
        .size(left + right, PILL)
}

/// Two spacers hold something in the middle under the sky, which has this much room to its left
/// and right. It takes the same from both until one of them runs out at the end of the screen,
/// and the rest from the other.
pub fn centred(left: f32, right: f32, what: El) -> El {
    let spacer = |wide: f32| el().w(wide).shrink_by(1000. / wide);
    row().child(spacer(left)).child(what).child(spacer(right))
}

/// What a right-click turns the pill into. It is the same pill with other words in it, and all of
/// it is the button.
fn quit() -> El {
    motion::give(row(), 0.98)
        .key("quit")
        .transition(Transition::none())
        .role("button")
        .hit()
        .h(PILL)
        .px(ENDS)
        .center_y()
        .radius(PILL / 2.)
        .hover(Color::WHITE.alpha(0.15))
        .child(text(QUIT).font(WORDS).color(Color::WHITE))
        .on_press(|s: &mut Sky, tx: &mut Tx| {
            // It can come up right under the pointer, where the words were a moment ago.
            if tx.clock() - s.opened > 0.35 {
                s.send(Msg::Quit(clicked(tx)))
            }
        })
}

/// Keep the original surface under the grab and move only its picture.
#[derive(Clone)]
pub enum DragImage {
    /// For [`othersky_desktops::Drag::Picture`].
    Floating(rune::OverlayHandle<(ShaderSpec, Option<ShaderUniforms>)>),
    /// For [`othersky_desktops::Drag::Painted`].
    Fixed(Vec<rune::OverlayHandle<crate::answers_windows::Page>>),
}

#[derive(Default)]
pub struct Preview {
    at: [f32; 2],
    pub size: [f32; 2],
    picture: Option<(ShaderSpec, ShaderUniforms)>,
}

impl Preview {
    fn visible(&self, [x, y]: [f32; 2]) -> bool {
        self.picture.is_some()
            && self.at[0] < x + self.size[0]
            && self.at[0] + AIR > x
            && self.at[1] < y + self.size[1]
            && self.at[1] + AIR > y
    }
    pub fn paint(&self, root: El, origin: [f32; 2]) -> El {
        let Some((shader, uniforms)) = &self.picture else {
            return root;
        };
        root.child(
            el().absolute(self.at[0] - origin[0], self.at[1] - origin[1])
                .size(AIR, AIR)
                .shader(ElementShader::new(shader).uniforms(uniforms.clone())),
        )
    }
}

pub fn drag_image(app: &mut rune::App<()>, shader: ShaderSpec) -> DragImage {
    DragImage::Floating(
        app.overlay(
            rune::OverlaySpec::new(
                "Othersky drag",
                (AIR, AIR),
                |(spec, uniforms): &(ShaderSpec, Option<ShaderUniforms>), cx| {
                    cx.zoom(crate::Primary::current().scale.recip());
                    let area = el().size(AIR, AIR);
                    match uniforms {
                        Some(u) => area.shader(ElementShader::new(spec).uniforms(u.clone())),
                        None => area,
                    }
                },
            )
            .prewarm_shaders([shader.clone()])
            .options(rune::OverlayOptions {
                input: rune::OverlayInput::None,
                prewarm: true,
                ..Default::default()
            })
            .exclusive_zone(rune::ExclusiveZone::Ignore),
            (shader, None),
        ),
    )
}

impl Sky {
    fn snapshot(&self) {
        if let Some(image) = &self.drag_image {
            image.paint(Some((self.shader.clone(), self.air.uniforms(&self.aim()))));
        }
    }
}

impl DragImage {
    fn paint(&self, picture: Option<(ShaderSpec, ShaderUniforms)>) {
        match self {
            Self::Fixed(pages) => {
                for page in pages {
                    let picture = picture.clone();
                    page.update(move |p, tx| {
                        p.preview.picture = picture;
                        tx.instant()
                    });
                }
            }
            Self::Floating(image) => image.update(move |(_, u), tx| {
                *u = picture.map(|(_, uniforms)| uniforms);
                tx.instant()
            }),
        }
    }
}

pub fn clear_preview(image: &DragImage) {
    image.paint(None);
}

pub fn follow(image: &DragImage, [x, y]: [f32; 2]) {
    let inset = (AIR - SKY) / 2.;
    match image {
        DragImage::Fixed(pages) => {
            for page in pages {
                page.update_if(move |p, tx| {
                    let was_visible = p.preview.visible(p.origin);
                    p.preview.at = [x - inset, y - inset];
                    tx.instant();
                    was_visible || p.preview.visible(p.origin)
                });
            }
        }
        DragImage::Floating(image) => {
            crate::outputs::place(image, [x - inset, y - inset, AIR, AIR]);
            image.show();
        }
    }
}

pub fn view(s: &Sky, cx: &mut Cx<Sky>) -> El {
    s.calm.set(cx.is_reduced_motion());
    let mood = s.mood;
    let [x, y] = [(WIDTH - SKY) / 2., (HEIGHT - SKY) / 2.];
    let inset = (AIR - SKY) / 2.;
    // The plain ball under the shader shows until it is ready, or when it cannot run.
    let ball = el()
        .absolute((AIR - 39.) / 2., (AIR - 39.) / 2.)
        .size(39., 39.)
        .radius(19.5)
        .fill(c(match mood {
            Mood::Off | Mood::SigningIn | Mood::Connecting => 0x1a1f57,
            _ => 0x3b8df0,
        }));
    let air = el()
        .key("air")
        .opacity(if s.carrying { 0. } else { 1. })
        .absolute(x - inset, y - inset)
        .size(AIR, AIR)
        .child(ball)
        .shader(ElementShader::new(&s.shader).uniforms(s.air.uniforms(&s.aim())));
    let sky = touch(Part::Sky, grip(el()))
        .key("sky")
        .label(words(mood, &s.task).to_string())
        .absolute(x, y)
        .size(SKY, SKY)
        .radius(SKY / 2.);
    // Keeps hold of the pointer on its way from the sky to the pill.
    let mut bridge = touch(Part::Bridge, el())
        .key("bridge")
        .absolute(x, beside(s, GAP) + if s.room.above { GAP } else { -GAP })
        .size(SKY, GAP);
    if s.open() {
        bridge = bridge.hit()
    }
    motion::still(el())
        .w_full()
        .h_full()
        .on_secondary_press(|s: &mut Sky, _, tx| {
            s.quitting = !s.quitting;
            s.opened = tx.clock();
            s.snap = false;
            if s.typing {
                s.send(Msg::Close)
            }
            tx.animated()
        })
        .child(pill(s, mood))
        .child(bridge)
        .child(air)
        .child(sky)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sky(mood: Mood) -> Sky {
        let mut s = Sky::new(
            std::sync::mpsc::channel().0,
            Quirks::of(othersky_core::Desktop::X11),
        );
        turn(&mut s, mood);
        s
    }
    fn turn(s: &mut Sky, mood: Mood) {
        s.mood = mood;
        s.hears = !matches!(
            mood,
            Mood::Off | Mood::SigningIn | Mood::Connecting | Mood::Muted | Mood::NoMicrophone
        );
    }
    /// Lets `seconds` pass and returns the biggest change of voice, night and speech in a step.
    fn pass(s: &mut Sky, seconds: f32) -> f32 {
        let mut most = 0f32;
        for _ in 0..(seconds * 30.) as usize {
            let before = [s.air.voice, s.air.night, s.air.speech];
            let aim = s.aim();
            s.air.step(&aim, 1. / 30.);
            let after = [s.air.voice, s.air.night, s.air.speech];
            for (a, b) in before.into_iter().zip(after) {
                most = most.max((a - b).abs())
            }
        }
        most
    }
    fn pace(s: &Sky) -> Option<f64> {
        s.air.pace(&s.aim())
    }

    #[test]
    fn an_off_sky_draws_nothing_and_a_silent_one_little() {
        let mut s = sky(Mood::Off);
        assert_eq!(pace(&s), None);
        s.voice = 0.8;
        assert_eq!(pace(&s), None, "off means it does not react to a voice");
        s.voice = 0.;
        turn(&mut s, Mood::Listening);
        assert_eq!(pace(&s), Some(Air::LIVELY));
        pass(&mut s, 3.);
        assert_eq!(pace(&s), Some(Air::QUIET));
        turn(&mut s, Mood::Off);
        pass(&mut s, 3.);
        assert_eq!(pace(&s), None);
    }

    #[test]
    fn a_voice_swells_it_quickly_but_never_in_one_jump() {
        let mut s = sky(Mood::Listening);
        pass(&mut s, 2.);
        s.voice = 1.;
        assert!(pass(&mut s, 0.1) < 0.6);
        assert!(s.air.voice > 0.85, "slow to answer: {}", s.air.voice);
        s.voice = 0.;
        assert!(pass(&mut s, 0.5) < 0.3);
        assert!(s.air.voice < 0.05);
    }

    #[test]
    fn blue_and_moving_with_the_voice_mean_it_hears() {
        for mood in [Mood::Connecting, Mood::NoMicrophone, Mood::Muted] {
            let mut s = sky(mood);
            s.voice = 1.;
            pass(&mut s, 2.);
            assert_eq!(s.air.colours[0], 0., "{mood:?}");
            assert_eq!(s.air.voice, 0.);
        }
        let mut s = sky(Mood::Connecting);
        pass(&mut s, 2.);
        assert!(s.air.night > 0.5, "dim until it is connected");
    }

    #[test]
    fn it_wakes_with_a_ring_only_when_it_starts_to_hear() {
        let mut s = sky(Mood::Connecting);
        pass(&mut s, 1.);
        assert_eq!(s.air.ring, None);
        turn(&mut s, Mood::Listening);
        pass(&mut s, 0.1);
        assert!(s.air.ring.is_some());
        assert!(s.air.night > 0.2, "the dawn can be seen");
        pass(&mut s, 2.);
        turn(&mut s, Mood::Working);
        s.air.ring = None;
        pass(&mut s, 0.2);
        assert_eq!(s.air.ring, None, "it was awake already");
    }

    #[test]
    fn a_note_sends_one_ring_all_the_way_out() {
        let mut s = sky(Mood::Listening);
        pass(&mut s, 2.);
        s.notes += 1;
        pass(&mut s, 0.5);
        assert!(s.air.ring.is_some_and(|r| r > 0.3));
        pass(&mut s, 1.);
        assert_eq!(s.air.ring, None);
    }

    #[test]
    fn the_last_ring_finishes_after_it_stops_speaking() {
        let mut s = sky(Mood::Listening);
        s.speaking = 0.7;
        pass(&mut s, 1.5);
        let half_way = s.air.ring.unwrap();
        s.speaking = 0.;
        pass(&mut s, 0.1);
        assert!(s.air.ring.unwrap() > half_way);
        pass(&mut s, 1.2);
        assert_eq!(s.air.ring, None);
    }

    #[test]
    fn less_motion_keeps_the_light_and_drops_the_movement() {
        let mut s = sky(Mood::Listening);
        s.calm.set(true);
        pass(&mut s, 2.);
        assert_eq!(pace(&s), None, "clouds stand still");
        let clouds = s.air.clouds;
        (s.voice, s.speaking) = (0.8, 0.8);
        pass(&mut s, 1.);
        assert!(s.air.voice > 0.7 && s.air.speech > 0.7);
        assert_eq!((s.air.clouds, s.air.ring), (clouds, None));
    }

    #[test]
    fn what_matters_most_is_what_it_says() {
        let mut s = sky(Mood::Working);
        s.task = "Fixing the limit".into();
        assert_eq!(words(s.mood, &s.task), "Fixing the limit");
        turn(&mut s, Mood::Paused);
        assert_eq!(words(s.mood, &s.task), "Paused");
        turn(&mut s, Mood::YourTurn);
        assert_eq!(words(s.mood, &s.task), "Your turn");
        turn(&mut s, Mood::Off);
        assert_eq!(words(s.mood, &s.task), "Off");
    }

    #[test]
    fn every_button_has_a_use() {
        assert_eq!(buttons(Mood::Listening, false).len(), 3);
        assert_eq!(buttons(Mood::Off, false).len(), 2);
        // Nothing to mute without a microphone.
        assert_eq!(buttons(Mood::NoMicrophone, false).len(), 2);
    }
}
