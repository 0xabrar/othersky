//! Othersky's own mouse pointer: a small arrow in a window that clicks pass through.
//!
//! `motion` decides where it is and how it looks at each moment, and `pointer.wgsl` draws that.
mod flight;
mod motion;
#[cfg(test)]
mod tests;

use motion::{Motion, Pose, TIP};
use rune::{
    App, Color, Cx, El, ElementShader, OverlayHandle, OverlayInput, OverlayOptions, OverlaySpec,
    ShaderPending, ShaderSpec, ShaderUniforms, Tx, el,
};
use std::{cell::Cell, f32::consts::FRAC_PI_4, sync::LazyLock, time::Duration};

/// How big it is on the screen: a little taller than an ordinary pointer.
const SIZE: f32 = 0.75;
/// The window's side, with room for the glow whichever way the arrow turns around its tip.
const SIDE: f32 = 124.;
/// The box `shape` fills and the arrow's middle in it, in the arrow's own points, with room for the
/// shadow.
const BOX: f32 = 40.;
const MIDDLE: f32 = 17.;
static SHADER: LazyLock<ShaderSpec> =
    LazyLock::new(|| ShaderSpec::new(include_str!("pointer/pointer.wgsl")));

/// The pointer on the screen. Every place is in desktop pixels. Call it from any thread.
#[derive(Clone)]
pub struct Pointer(OverlayHandle<Stage>);

impl Pointer {
    pub fn new(app: &mut App<()>) -> Self {
        let options = OverlayOptions {
            input: OverlayInput::None,
            ..Default::default()
        };
        let handle = app.overlay(
            OverlaySpec::new("Othersky pointer", (SIDE, SIDE), view)
                .options(options)
                .exclusive_zone(rune::ExclusiveZone::Ignore)
                .prewarm_shaders([SHADER.clone()])
                .poll(Stage::poll),
            Stage {
                motion: Motion::new(),
                pose: None,
                clock: 0.,
                corner: [f32::NAN; 2],
                calm: Cell::new(false),
                window: None,
            },
        );
        let window = handle.clone();
        handle.update(|s, _| s.window = Some(window));
        Self(handle)
    }
    /// Move there so that it has arrived when `ms` is over. 0 means the click already happened.
    pub fn target(&self, to: [f32; 2], ms: u64) {
        self.change(move |m| m.target(to, ms));
    }
    /// Be there now, for every step of a drag, a drawing or a game.
    pub fn follow(&self, at: [f32; 2]) {
        self.change(move |m| m.follow(at));
    }
    pub fn think(&self, on: bool) {
        self.change(move |m| m.think(on));
    }
    pub fn leave(&self) {
        self.change(Motion::leave);
    }
    fn change(&self, f: impl FnOnce(&mut Motion) + Send + 'static) {
        self.0.update_if(move |s, tx| {
            s.catch_up(tx);
            let gone = s.motion.gone();
            f(&mut s.motion);
            let changed = s.advance(tx);
            if gone
                && !s.motion.gone()
                && let Some(window) = &s.window
            {
                window.show()
            }
            changed
        });
    }
}

struct Stage {
    motion: Motion,
    /// What the window shows. Nothing until it has been shown once.
    pose: Option<Pose>,
    clock: f64,
    /// The window's top left, in desktop pixels.
    corner: [f32; 2],
    calm: Cell<bool>,
    window: Option<OverlayHandle<Self>>,
}

impl Stage {
    fn poll(&mut self, _: f64, tx: &mut Tx) -> bool {
        self.catch_up(tx);
        self.advance(tx)
    }
    /// Bring the motion up to this moment.
    fn catch_up(&mut self, tx: &Tx) {
        let dt = (tx.clock() - self.clock).max(0.) as f32;
        self.clock = tx.clock();
        // The first target arrives before the pointer has a window scale of its own.
        self.motion.unit = crate::Primary::current().scale * SIZE;
        self.motion.calm = self.calm.get();
        self.motion.step(dt);
    }
    /// Show where it is now and ask for the next step. True when there is something new to draw.
    fn advance(&mut self, tx: &mut Tx) -> bool {
        if let Some(seconds) = self.motion.next() {
            tx.wake_after(Duration::from_secs_f32(seconds));
        }
        let pose = self.motion.pose();
        if self.pose == Some(pose) {
            return false;
        }
        self.pose = Some(pose);
        self.place(self.motion.unit / SIZE);
        if self.motion.gone()
            && let Some(window) = &self.window
        {
            window.hide()
        }
        tx.instant();
        true
    }
    /// The window stands on whole pixels. The arrow covers the rest of the way inside it.
    fn place(&mut self, scale: f32) {
        let corner = self
            .motion
            .pose()
            .tip
            .map(|v| (v - SIDE / 2. * scale).floor());
        if corner == self.corner {
            return;
        }
        self.corner = corner;
        if let Some(window) = &self.window {
            crate::outputs::place_pixels(window, [corner[0], corner[1], SIDE * scale, SIDE * scale])
        }
    }
}

fn view(s: &Stage, cx: &mut Cx<Stage>) -> El {
    s.calm.set(cx.is_reduced_motion());
    let Some(pose) = s.pose else { return el() };
    let scale = crate::Primary::current().scale;
    let tip = [0, 1].map(|i| (pose.tip[i] - s.corner[i]) / scale);
    // It grows the last bit as it comes, and shrinks it as it goes.
    let zoom = SIZE
        * if s.calm.get() {
            1.
        } else {
            0.88 + 0.12 * pose.shown
        };
    let soft = if s.calm.get() {
        0.
    } else {
        3. * (1. - pose.shown)
    };
    arrow(SIDE, tip, zoom, &pose, soft, Color::BLACK, Color::WHITE).opacity(pose.shown)
}

/// How far from the top left of `shape` its tip is, both ways.
pub fn tip(size: f32) -> f32 {
    (MIDDLE - TIP * FRAC_PI_4.sin()) * size / BOX
}
/// The same arrow standing still, in a square of `size` points.
pub fn shape(size: f32, ink: Color, edge: Color) -> El {
    let zoom = size / BOX;
    let tip = [tip(size); 2];
    let pose = Pose {
        tip,
        turn: 0.,
        width: 1.,
        length: 1.,
        glow: 0.,
        shown: 1.,
    };
    arrow(size, tip, zoom, &pose, 0., ink, edge)
}

fn arrow(
    size: f32,
    tip: [f32; 2],
    zoom: f32,
    pose: &Pose,
    soft: f32,
    ink: Color,
    edge: Color,
) -> El {
    let uniforms = ShaderUniforms::new()
        .vec4([tip[0], tip[1], pose.turn - FRAC_PI_4, zoom])
        .vec4([pose.width, pose.length, pose.glow, soft])
        .color(ink)
        .color(edge);
    el().size(size, size).a11y_hidden().shader(
        ElementShader::new(&*SHADER)
            .uniforms(uniforms)
            .pending(ShaderPending::Hidden),
    )
}
