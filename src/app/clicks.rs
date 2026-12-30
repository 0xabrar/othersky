//! Whose click it was, and whether it can mean what it would do.
use super::ms;
use std::time::Instant;

/// A click on something of ours that Skydive may not use.
#[derive(Clone, Copy, Debug)]
pub struct Click {
    /// When Skydive last pressed right there.
    pub skydive: Option<Instant>,
    /// The person's last press anywhere, or None where no device can be read.
    pub person: Option<Option<Instant>>,
}

/// Where no device can be read, Skydive's press and the click have to come together, or the
/// person's own click in the same place would be lost.
pub(super) fn by_skydive(click: Click, now: Instant) -> bool {
    let Some(pressed) = click.skydive else {
        return false;
    };
    let since = now.saturating_duration_since(pressed);
    match click.person {
        // Skydive waits longer than this after the person's press.
        Some(Some(theirs)) if theirs + ms(1000) >= pressed => false,
        Some(_) => since < ms(2000),
        None => since < ms(400),
    }
}

/// A busy computer can hand a click to our window well after the button went down. Skydive's own
/// clicks never get this far, since hands refuses them on a question.
pub(super) fn matching(down: Instant, press: Option<Instant>) -> Option<Instant> {
    press.filter(|at| *at <= down && down.duration_since(*at) <= ms(500))
}

/// A click that began, by both accounts, after `ready` and not long ago.
pub(super) fn fresh(ready: Instant, down: Instant, press: Option<Instant>, now: Instant) -> bool {
    let counts = |at: Instant| at >= ready && now.duration_since(at) < ms(2000);
    counts(down) && press.is_some_and(counts)
}

/// Anyone may mute. Only the person unmutes.
pub(super) fn may_toggle(muted: bool, person: bool) -> bool {
    !muted || person
}

/// Two presses of Escape within half a second.
#[derive(Default)]
pub(super) struct Escapes(Option<u32>);
impl Escapes {
    /// True for the second one, which uses up both. `time` is in milliseconds and may wrap.
    pub fn twice(&mut self, time: u32) -> bool {
        if self.0.take().is_some_and(|t| time.wrapping_sub(t) <= 500) {
            return true;
        }
        self.0 = Some(time);
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_click_must_begin_after_the_pill_has_stayed_put() {
        let start = Instant::now();
        let t = |after| start + ms(after);
        let ready = t(900);
        // A press already on its way, or a button held past the quiet time.
        assert!(!fresh(ready, t(50), Some(t(50)), t(950)));
        assert!(!fresh(ready, t(899), Some(t(899)), t(1000)));
        assert!(!fresh(ready, t(900), Some(t(900)), t(2900)));
        assert!(fresh(ready, t(900), Some(t(900)), t(999)));
        // Moving under a held pointer starts a new quiet time.
        assert!(!fresh(t(1750), t(900), Some(t(900)), t(1800)));
    }

    #[test]
    fn the_real_button_must_match_this_press() {
        let start = Instant::now();
        let t = |after| start + ms(after);
        for (press, counts) in [
            (None, false),
            (Some(t(499)), false),
            (Some(t(1001)), false),
            (Some(t(990)), true),
            (Some(t(816)), true),
        ] {
            let press = matching(t(1000), press);
            assert_eq!(fresh(start, t(1000), press, t(1010)), counts);
        }
    }

    #[test]
    fn a_click_is_skydives_only_right_where_and_when_it_pressed() {
        let start = Instant::now();
        let t = |after| start + ms(after);
        let by_skydive = |skydive, person, now| by_skydive(Click { skydive, person }, now);
        // It pressed somewhere else, or never.
        assert!(!by_skydive(None, Some(None), t(5000)));
        assert!(!by_skydive(None, None, t(5000)));
        // Its own click, also on a slow computer.
        assert!(by_skydive(Some(t(5000)), None, t(5050)));
        assert!(by_skydive(Some(t(5000)), Some(None), t(5900)));
        assert!(by_skydive(Some(t(5000)), Some(Some(t(1000))), t(5050)));
        // The person clicked there too, a moment before or after.
        for theirs in [4800, 5040, 6000] {
            assert!(!by_skydive(Some(t(5000)), Some(Some(t(theirs))), t(6010)));
        }
        // Without a device to read, only time tells.
        assert!(!by_skydive(Some(t(5000)), None, t(5500)));
    }

    #[test]
    fn two_presses_within_half_a_second_consume_the_pair() {
        let mut escapes = Escapes::default();
        for (t, expected) in [
            (1, false),
            (502, false),
            (1002, true),
            (1100, false),
            (1200, true),
        ] {
            assert_eq!(escapes.twice(t), expected)
        }
    }

    #[test]
    fn only_a_person_can_turn_the_mic_back_on() {
        assert!(may_toggle(false, false));
        assert!(!may_toggle(true, false));
        assert!(may_toggle(true, true));
    }
}
