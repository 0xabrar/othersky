//! The content of a shortcut's row: its name, its keys, and what happens while the person
//! presses a new one. The keys always sit against the right edge, and the row keeps its height,
//! so nothing around it moves.
use crate::{c, label, motion, panel::Palette};
use rune::{Beat, Color, Easing, El, Live, LoopSpec, Sequence, Transition, col, el, row};

/// Holds the name and two short lines under it.
pub const HEIGHT: f32 = 52.;
const CAP: f32 = 25.;
const GAP: f32 = 4.;
/// The row without its padding.
const WIDTH: f32 = 360.;
/// Room for the longest shortcut. It never changes, so a key's place in it is its place in the
/// row, and keys do not drift in or out with their group.
const KEYS: f32 = 280.;
/// A saved shortcut lights up once and settles.
const GLOW: &[Beat] = &[
    Beat::new(0.).opacity(0.),
    Beat::new(0.08).opacity(1.).easing(Easing::EASE_OUT),
    Beat::new(0.2).opacity(1.),
    Beat::new(0.65).opacity(0.).easing(Easing::EASE),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Stage {
    #[default]
    Resting,
    /// Listening for keys.
    Recording,
    /// Still listening. Says why the last keys cannot be used.
    Refused(String),
    /// The desktop was asked for these keys.
    Waiting,
    /// Resting again, with keys that were chosen just now.
    Saved,
}

/// One row's keys. Give it every change through [`Keycaps::set`], in an update that calls
/// `Tx::animated`, since the keys come from another thread.
#[derive(Default)]
pub struct Keycaps {
    keys: Vec<String>,
    held: Vec<String>,
    stage: Stage,
    shake: Shake,
}
struct Shake(Live<[f32; 2]>);
impl Default for Shake {
    fn default() -> Self {
        Self(Live::new([0.; 2]))
    }
}
impl Keycaps {
    /// `held` are the keys that are down right now. They only look pressed while recording.
    pub fn set(&mut self, keys: Vec<String>, held: Vec<String>, stage: Stage) {
        let news = self.stage != stage || self.keys != keys;
        if news && matches!(stage, Stage::Refused(_)) {
            // A push to the side that rings out on its own. A second one adds to the first.
            self.shake.0.set_with_velocity([0.; 2], [-150., 0.]);
        }
        self.keys = keys;
        self.held = held;
        self.stage = stage;
    }
    fn recording(&self) -> bool {
        matches!(self.stage, Stage::Recording | Stage::Refused(_))
    }
    /// What the row says under its name.
    fn status(&self) -> Option<&str> {
        match &self.stage {
            Stage::Resting | Stage::Saved => None,
            Stage::Refused(why) => Some(why),
            Stage::Waiting if self.keys.is_empty() => None,
            Stage::Waiting => Some("Waiting for your desktop"),
            Stage::Recording if self.keys.is_empty() => Some("Press the keys you want"),
            Stage::Recording => Some("Now press a letter"),
        }
    }

    pub fn view(&self, title: El, hovered: bool, p: Palette) -> El {
        let refused = matches!(self.stage, Stage::Refused(_));
        let mut words = col()
            .key("words")
            .max_w(WIDTH - self.keys_width())
            .animated_changes()
            .motion(motion::MAKE_ROOM)
            .child(title.key("title"));
        if let Some(status) = self.status() {
            let colour = if refused { p.ink } else { p.sub };
            words = words.child(motion::fade(
                label(status.to_owned(), 13., 430., colour)
                    .key("status")
                    .wrap(),
            ))
        }

        let mut caps = row()
            .key("caps")
            .pin(None, Some(0.), Some(0.), None)
            .size(KEYS, HEIGHT)
            .justify_end()
            .center_y()
            .gap(GAP)
            .animated_changes()
            .motion(motion::MAKE_ROOM)
            .live_offset(self.shake.0.smooth(motion::SHAKE));
        if hovered && !self.recording() && (1..=3).contains(&self.keys.len()) {
            caps = caps.child(motion::fade(
                label("Change", 14., 420., p.sub).key("change").mr(7.),
            ))
        }
        for key in &self.keys {
            caps = caps.child(self.cap(key, p))
        }
        if self.recording() && !refused {
            caps = caps.child(slot(p))
        } else if self.keys.is_empty() {
            caps = caps.child(motion::fade(
                label("Not set", 14., 450., p.sub).key("not set"),
            ))
        }

        row()
            .size(WIDTH, HEIGHT)
            .center_y()
            .child(words)
            .child(caps)
    }

    /// About how wide the keys are, so the words can wrap before them.
    fn keys_width(&self) -> f32 {
        let slot = if self.stage == Stage::Recording { 1 } else { 0 };
        let keys = self.keys.iter().map(|k| 14. + 7.6 * short(k).len() as f32);
        let all: f32 = keys.map(|w| w.max(CAP) + GAP).sum();
        all + slot as f32 * CAP + 10.
    }

    fn cap(&self, key: &str, p: Palette) -> El {
        let down = self.recording() && self.held.iter().any(|h| h == key);
        // Another letter takes the first one's place, so it changes there. Ctrl and the like
        // come and go as themselves.
        let id = if modifier(key) { key } else { "letter" };
        let crowded = self.keys.len() > 3;
        motion::key(el())
            .key(id.to_owned())
            .h(CAP)
            .min_w(CAP)
            .px(if crowded { 5. } else { 7. })
            .center()
            .radius(6.5)
            .motion(motion::MAKE_ROOM)
            .offset(0., if down { 1. } else { 0. })
            .offset_motion(motion::KEY)
            .fill(if p.dark { c(0x30353f) } else { p.card })
            .border(1., if down { p.on } else { p.ink.alpha(0.13) })
            .shadow(
                if down { 0. } else { 1.5 },
                0.,
                p.ink.alpha(if down { 0. } else { 0.15 }),
            )
            .child(
                label(short(key).to_owned(), 13., 570., p.ink)
                    .max_w(200.)
                    .truncate(),
            )
            .children((self.stage == Stage::Saved).then(|| glow(p)))
    }
}

fn glow(p: Palette) -> El {
    el().key("glow")
        .pin(Some(0.), Some(0.), Some(0.), Some(0.))
        .radius(6.5)
        .fill(p.on.alpha(0.12))
        .border(1.5, p.on)
        .transition(Transition::none())
        .looping(LoopSpec::sequence(Sequence::new(GLOW)).essential(true))
}
/// The empty place the next key goes to. It breathes, so the row is clearly listening.
fn slot(p: Palette) -> El {
    motion::fade(el())
        .key("slot")
        .size(CAP, CAP)
        .radius(6.5)
        .motion(motion::MAKE_ROOM)
        .child(
            el().size(CAP, CAP)
                .radius(6.5)
                .fill(Color::TRANSPARENT)
                .border(1.5, p.on)
                .border_dash(3., 3.)
                .looping(LoopSpec::opacity(1.6, 0., 0.45, 1.)),
        )
}
fn modifier(key: &str) -> bool {
    matches!(key, "Ctrl" | "Alt" | "Shift" | "Super")
}
fn short(key: &str) -> &str {
    match key {
        "PageUp" => "PgUp",
        "PageDown" => "PgDn",
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(all: &str) -> Vec<String> {
        all.split_whitespace().map(String::from).collect()
    }

    #[test]
    fn says_what_to_do_next_and_why_not() {
        let mut row = Keycaps::default();
        row.set(keys("Ctrl Alt A"), vec![], Stage::Resting);
        assert_eq!(row.status(), None);
        row.set(vec![], vec![], Stage::Recording);
        assert_eq!(row.status(), Some("Press the keys you want"));
        row.set(keys("Ctrl"), keys("Ctrl"), Stage::Recording);
        assert_eq!(row.status(), Some("Now press a letter"));
        row.set(
            keys("K"),
            vec![],
            Stage::Refused("Add Ctrl, Alt or Super".into()),
        );
        assert_eq!(row.status(), Some("Add Ctrl, Alt or Super"));
        row.set(keys("Ctrl K"), vec![], Stage::Saved);
        assert_eq!(row.status(), None);
    }
}
