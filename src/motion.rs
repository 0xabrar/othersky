//! Every movement in the app, named once. Rune springs every layout change unless told not to,
//! so a surface lands its changes at once with [`still`] and opens up only what is named here.
//!
//! Rune plays entrances and exits only for a change it saw a click or key cause. One that comes
//! from another thread (`OverlayHandle::update`) needs `Tx::animated` in the update.
use rune::{AnimExt, Curve, Easing, El, Spring, SpringPair, Transition};

/// Quick at once, then a long settle. The design's `--eo`.
const OUT: Easing = Easing::cubic(0.23, 1., 0.32, 1.);

/// The edge of the pill beside the sky, which covers and uncovers what is in it.
pub const EDGE: Curve = Curve::tween(0.2, OUT);
/// The pill showing, and going with its edge.
pub const PILL_IN: Curve = Curve::tween(0.1, Easing::EASE);
pub const PILL_OUT: Curve = Curve::tween(0.15, Easing::EASE);
/// The pill getting out of the way of a drag.
pub const PILL_DRAG: Curve = Curve::tween(0.08, Easing::EASE);
pub const KNOB: Curve = Curve::tween(0.18, OUT);
pub const COLOUR: Spring = Spring::new(0.16, 0.);
/// The thinking rings lighting up.
pub const RING: Curve = Curve::tween(0.18, Easing::EASE);
const HOVER: Curve = Curve::tween(0.14, Easing::EASE);
const PRESS: Curve = Curve::tween(0.16, OUT);

/// Keys making room for one another. A spring keeps its speed when the next key comes early.
pub const MAKE_ROOM: Spring = Spring::new(0.14, 0.);
/// A key going down under the finger, and coming up again.
pub const KEY: Curve = Curve::tween(0.1, OUT);
/// Small things that show or go in place.
pub const FADE: Curve = Curve::tween(0.12, Easing::EASE);
/// Rings out after a push, for the small shake of a refused shortcut.
pub const SHAKE: Spring = Spring::new(0.3, 0.55);

/// Everything inside lands at once, colours too: a choice is made the moment it is clicked.
/// Hovers fade.
pub fn still(surface: El) -> El {
    surface
        .instant_changes()
        .motion(Spring::NONE)
        .hover_motion_within(HOVER, HOVER)
}
/// A quick fade and a slight growth, for a surface that was not there before.
pub fn arrive() -> Transition {
    let spring = Spring::new(0.16, 0.);
    Transition::scale(0.97).springs(SpringPair::new(spring, spring))
}
/// The small give of a button under the pointer.
pub fn give(button: El, scale: f32) -> El {
    button.press_scale(scale).press_motion(PRESS, PRESS)
}
/// The typing field's own window, on top of the pill. The pill needs a moment to open under it,
/// or the words would stand outside it. The window has no fill, so the buttons gliding aside
/// under it can be seen.
pub fn typing(field: El) -> El {
    let at_once = Curve::tween(0.02, Easing::LINEAR);
    field
        .transition(Transition::opacity())
        .transition_motion(at_once.delay(0.05), at_once)
}
/// A new answer rises 5 px as it fades in, and only fades as it goes. Key it by its id or its
/// place, not its text: words drawn again in the same place then change where they are.
pub fn answer(note: El) -> El {
    note.transition(Transition::asymmetric(
        Transition::offset(0., 5.).combined(Transition::opacity()),
        Transition::opacity(),
    ))
    .transition_motion(Curve::tween(0.18, OUT), FADE)
    .transition_opacity_motion(Curve::tween(0.18, Easing::EASE), FADE)
}
/// A question grows out of what it is about, and fades once it is over. One that is replaced
/// by the next goes at once, so two never lie over each other.
pub fn ask(pill: El, [x, y]: [f32; 2], over: bool) -> El {
    pill.origin(x, y)
        .transition(Transition::asymmetric(
            Transition::scale(0.9).combined(Transition::opacity()),
            if over {
                Transition::opacity()
            } else {
                Transition::none()
            },
        ))
        .transition_motion(Spring::new(0.26, 0.22), FADE)
        .transition_opacity_motion(Curve::tween(0.1, Easing::EASE), FADE)
}
/// A key pops in where it belongs, and gives way in place.
pub fn key(cap: El) -> El {
    cap.transition(Transition::asymmetric(
        Transition::scale(0.9).combined(Transition::opacity()),
        Transition::scale(0.96).combined(Transition::opacity()),
    ))
    .transition_motion(Spring::new(0.24, 0.3), FADE)
    // It waits a moment for its neighbours to make room, and is gone before they close up.
    .transition_opacity_motion(
        Curve::tween(0.08, Easing::EASE).delay(0.03),
        Curve::tween(0.07, Easing::EASE),
    )
}
/// Fades in and out in place.
pub fn fade(part: El) -> El {
    part.transition(Transition::opacity())
        .transition_motion(FADE, FADE)
}
/// A menu growing out of the control above it.
pub fn menu(card: El) -> El {
    card.origin(0.85, 0.)
        .transition(Transition::scale(0.97).combined(Transition::opacity()))
        .transition_motion(Curve::tween(0.12, OUT), FADE)
}
