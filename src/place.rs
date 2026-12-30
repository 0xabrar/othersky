//! Where the sky sits and where things open around it. Pure sums in desktop points, so the
//! rules can be tested without a screen. `at` is always the top left of the 44 px sky.
use crate::settings::Place;

pub const SKY: f32 = 44.;
/// The words, buttons and typing field share one pill under the sky.
pub const PILL: f32 = 38.;
/// Between the sky and its pill, and between the pill and what opens under it.
pub const GAP: f32 = 8.;
/// The sky's window, centred on the sky. It holds the widest pill pushed all the way to one
/// side, above or below.
pub const WINDOW: [f32; 2] = [880., 214.];
/// Inside the pill, from its end to the words.
pub const PAD: f32 = 14.;
/// "Your turn" with the space after it, when it shares the pill with the typing field.
pub const YOUR_TURN: f32 = 84.;
pub const FIELD: f32 = 210.;
/// Three buttons with the space around them.
pub const BUTTONS: f32 = 114.;
const EDGE: f32 = 6.;

#[derive(Clone, Debug, PartialEq)]
pub struct Screen {
    pub id: String,
    /// `[x, y, width, height]` on the desktop.
    pub area: [f32; 4],
}

/// The room around the sky, for whatever opens beside it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Room {
    /// There is no room for the pill under the sky, so it goes above.
    pub above: bool,
    /// From the middle of the sky to the left and right ends of its screen.
    pub sides: [f32; 2],
}

impl Screen {
    fn holds(&self, [px, py]: [f32; 2]) -> bool {
        let [x, y, w, h] = self.area;
        px >= x && py >= y && px <= x + w && py <= y + h
    }
    /// The closest spot to `at` where something this big can be seen whole.
    fn keep(&self, at: [f32; 2], size: [f32; 2]) -> [f32; 2] {
        [0, 1].map(|i| {
            let near = self.area[i] + EDGE;
            let far = self.area[i] + self.area[i + 2] - size[i] - EDGE;
            at[i].clamp(near, far.max(near))
        })
    }
}

fn apart(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}
/// Every corner of the sky, with a little air around it, is on some screen.
fn seen(at: [f32; 2], screens: &[Screen]) -> bool {
    let [near, far] = [at.map(|v| v - EDGE), at.map(|v| v + SKY + EDGE)];
    [near, far, [near[0], far[1]], [far[0], near[1]]]
        .iter()
        .all(|corner| screens.iter().any(|s| s.holds(*corner)))
}
/// The closest place where the whole sky can be seen. It may lie across two screens that touch.
fn nearest(at: [f32; 2], screens: &[Screen]) -> [f32; 2] {
    if seen(at, screens) {
        return at;
    }
    screens
        .iter()
        .flat_map(|s| {
            let [x, y] = s.keep(at, [SKY; 2]);
            [[x, y], [at[0], y], [x, at[1]]]
        })
        .filter(|spot| seen(*spot, screens))
        .min_by(|a, b| apart(*a, at).total_cmp(&apart(*b, at)))
        .unwrap_or(at)
}
/// The screen the middle of the sky is on, or else the closest one.
fn under(at: [f32; 2], screens: &[Screen]) -> Option<&Screen> {
    let away = |s: &Screen| match s.holds(at.map(|v| v + SKY / 2.)) {
        true => 0.,
        false => 1. + apart(s.keep(at, [SKY; 2]), at),
    };
    screens.iter().min_by(|a, b| away(a).total_cmp(&away(b)))
}

/// Where the sky goes while it is dragged, and stays when let go. `grab` is where in the sky
/// the pointer took hold.
pub fn drag(pointer: [f32; 2], grab: [f32; 2], screens: &[Screen]) -> [f32; 2] {
    nearest([pointer[0] - grab[0], pointer[1] - grab[1]], screens)
}

/// What to save after a drag: the screen, and how far across it the sky is.
pub fn remember(at: [f32; 2], screens: &[Screen]) -> Option<Place> {
    let screen = under(at, screens)?;
    let [x, y] = [0, 1].map(|i| {
        let across = (screen.area[i + 2] - SKY).max(1.);
        (at[i] - screen.area[i]) / across
    });
    Some(Place {
        x,
        y,
        display: screen.id.clone(),
    })
}

/// Where the sky belongs. Ask at the start and whenever the screens change, always with the
/// place the person chose. While its own screen is gone it waits at the closest visible spot to
/// `now`, and the same question brings it back once the screen returns.
pub fn settle(chosen: &Place, now: Option<[f32; 2]>, screens: &[Screen]) -> [f32; 2] {
    let on = |s: &Screen| {
        let spot = [(0, chosen.x), (1, chosen.y)]
            .map(|(i, part)| (s.area[i] + (s.area[i + 2] - SKY) * part).round());
        nearest(spot, screens)
    };
    match (screens.iter().find(|s| s.id == chosen.display), now) {
        (Some(own), _) => on(own),
        // An empty name means the main screen, not an unplugged one.
        (None, Some(now)) if !chosen.display.is_empty() => nearest(now, screens),
        (None, _) => screens.first().map_or([EDGE; 2], on),
    }
}

/// The room around the sky. Ask when it has come to rest, not during a drag.
pub fn room(at: [f32; 2], screens: &[Screen]) -> Room {
    let Some(screen) = under(at, screens) else {
        return Room::default();
    };
    let [x, y, w, h] = screen.area;
    let middle = at[0] + SKY / 2.;
    Room {
        above: at[1] + SKY + GAP + PILL + EDGE > y + h,
        sides: [middle - x, x + w - middle],
    }
}
impl Default for Room {
    fn default() -> Self {
        Self {
            above: false,
            sides: [WINDOW[0] / 2.; 2],
        }
    }
}
impl Room {
    /// How far the pill may reach to the left and right of the middle of the sky.
    pub fn reach(&self) -> [f32; 2] {
        self.sides
            .map(|side| (side - EDGE).clamp(SKY / 2., WINDOW[0] / 2.))
    }
}

/// The sky's window as `[x, y, width, height]`.
pub fn window(at: [f32; 2]) -> [f32; 4] {
    let [w, h] = WINDOW;
    [at[0] + (SKY - w) / 2., at[1] + (SKY - h) / 2., w, h]
}

/// The typing field's window as `[x, y, width, height]`, in the open pill. `your_turn` says
/// the words "Your turn" stand before it.
pub fn field(at: [f32; 2], room: Room, your_turn: bool) -> [f32; 4] {
    let before = PAD + if your_turn { YOUR_TURN } else { 0. };
    let pill = before + FIELD + BUTTONS;
    let [left, right] = room.reach();
    let start = (-pill / 2.).max(-left).min(right - pill);
    let y = if room.above {
        at[1] - GAP - PILL
    } else {
        at[1] + SKY + GAP
    };
    [at[0] + SKY / 2. + start + before, y + 3., 196., PILL - 6.]
}

/// How much of its full size something can have, never more than 1. On a short screen it gets
/// smaller, so that it fits under the sky and its pill.
pub fn fit(at: [f32; 2], size: [f32; 2], screens: &[Screen]) -> f32 {
    /// Any smaller, and it is hard to read.
    const SMALLEST: f32 = 0.75;
    let Some(screen) = under(at, screens) else {
        return 1.;
    };
    let [w, h] = [2, 3].map(|i| screen.area[i] - 2. * EDGE);
    let under_the_pill = (h - SKY - GAP - PILL - GAP) / size[1];
    under_the_pill
        .max(SMALLEST)
        .min(w / size[0])
        .min(h / size[1])
        .min(1.)
}

/// Where something of this size opens by the sky: past the pill, centred on the sky, and pushed
/// aside just enough to stay on the screen. The settings and a note without a place use it.
pub fn open(at: [f32; 2], size: [f32; 2], screens: &[Screen]) -> [f32; 2] {
    let Some(screen) = under(at, screens) else {
        return at;
    };
    let past_pill = GAP + PILL + GAP;
    let above = room(at, screens).above;
    let x = at[0] + (SKY - size[0]) / 2.;
    let below = at[1] + SKY + if above { GAP } else { past_pill };
    let over = at[1] - size[1] - if above { past_pill } else { GAP };
    // A size from `fit` can miss by a rounding error.
    let fits = |y: f32| (screen.keep([x, y], size)[1] - y).abs() < 0.5;
    let spots = if above { [over, below] } else { [below, over] };
    if let Some(y) = spots.into_iter().find(|y| fits(*y)) {
        return screen.keep([x, y], size);
    }
    // Too tall for either. It goes beside the sky, past the end of the widest usual pill, which
    // is pushed aside near an end of the screen.
    const USUAL: f32 = 220.;
    let y = at[1] + (SKY - size[1]) / 2.;
    let [to_left, to_right] = room(at, screens).reach();
    let start = (-USUAL / 2.).max(-to_left).min(to_right - USUAL);
    let right = at[0] + SKY + start + USUAL;
    let left = at[0] + start - size[0];
    let x = if screen.keep([right, y], size)[0] == right {
        right
    } else {
        left
    };
    screen.keep([x, y], size)
}

/// Where a question about this point goes: just above it, or below when there is no room.
pub fn near(point: [f32; 2], size: [f32; 2], screens: &[Screen]) -> [f32; 2] {
    /// The tail takes 7 of this, and the rest leaves the button in sight.
    const AWAY: f32 = 30.;
    let Some(screen) = screens.iter().find(|s| s.holds(point)).or(screens.first()) else {
        return point;
    };
    let x = point[0] - crate::question::TAIL;
    let over = [x, point[1] - AWAY - size[1]];
    let below = [x, point[1] + AWAY];
    let fits = screen.keep(over, size)[1] == over[1];
    screen.keep(if fits { over } else { below }, size)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(id: &str, area: [f32; 4]) -> Screen {
        Screen {
            id: id.into(),
            area,
        }
    }
    fn one() -> Vec<Screen> {
        vec![screen("built-in", [0., 0., 1920., 1080.])]
    }
    /// A laptop with a smaller screen to its right, level at the top.
    fn two() -> Vec<Screen> {
        vec![
            screen("built-in", [0., 0., 1920., 1080.]),
            screen("desk", [1920., 0., 1280., 720.]),
        ]
    }

    #[test]
    fn a_card_too_tall_for_its_screen_shrinks_until_it_is_seen_whole() {
        let size = [420., 550.];
        for (area, whole) in [
            ([0., 0., 1920., 1080.], true),
            ([0., 0., 1280., 720.], true),
            ([1920., 0., 960., 540.], false),
            ([-640., -360., 640., 360.], false),
        ] {
            let screens = [screen("one", area)];
            let at = [area[0] + 300., area[1] + 6.];
            let fit = fit(at, size, &screens);
            assert_eq!(fit == 1., whole);
            let size = size.map(|v| v * fit);
            let [x, y] = open(at, size, &screens);
            assert!(x >= area[0] && y >= area[1]);
            assert!(x + size[0] <= area[0] + area[2] && y + size[1] <= area[1] + area[3]);
        }
    }
    #[test]
    fn stays_exactly_where_it_is_dropped() {
        for at in [[701., 333.], [40., 900.], [1500., 12.], [1900., 300.]] {
            let grab = [13., 30.];
            assert_eq!(drag([at[0] + grab[0], at[1] + grab[1]], grab, &two()), at);
        }
    }

    #[test]
    fn never_leaves_the_screens() {
        assert_eq!(drag([-500., -500.], [0.; 2], &one()), [6., 6.]);
        assert_eq!(drag([9000., 9000.], [0.; 2], &one()), [1870., 1030.]);
        // The empty corner under the smaller screen.
        let at = drag([2300., 1000.], [0.; 2], &two());
        assert!(seen(at, &two()), "{at:?}");
    }

    #[test]
    fn slides_along_the_top_from_one_screen_to_the_next_without_a_jump() {
        let mut last = drag([1800., -40.], [0.; 2], &two());
        for x in 1801..2100 {
            let at = drag([x as f32, -40.], [0.; 2], &two());
            assert!(apart(at, last) < 1.5, "jumped from {last:?} to {at:?}");
            last = at;
        }
    }

    #[test]
    fn comes_back_to_the_very_same_pixel() {
        for at in [[701., 333.], [1870., 1030.], [2500., 333.]] {
            let chosen = remember(at, &two()).unwrap();
            assert_eq!(settle(&chosen, None, &two()), at);
        }
    }

    #[test]
    fn the_default_sky_stays_centred_when_the_display_scale_changes() {
        let chosen = crate::settings::Settings::default().sky;
        let at = settle(&chosen, None, &one());
        let scaled = [screen("built-in", [0., 0., 960., 540.])];
        let moved = settle(&chosen, Some(at), &scaled);
        assert_eq!(moved, [458., 6.]);
        assert_eq!(settle(&chosen, Some(moved), &one()), at);
    }

    #[test]
    fn waits_nearby_while_its_screen_is_gone_and_then_goes_home() {
        let at = [2500., 300.];
        let chosen = remember(at, &two()).unwrap();
        let waiting = settle(&chosen, Some(at), &one());
        assert_eq!(waiting, [1870., 300.]);
        assert_eq!(settle(&chosen, Some(waiting), &two()), at);
    }

    #[test]
    fn starts_on_a_screen_that_is_there() {
        let chosen = remember([2500., 300.], &two()).unwrap();
        assert!(seen(settle(&chosen, None, &one()), &one()));
    }

    #[test]
    fn words_go_above_only_when_they_do_not_fit_below() {
        assert!(!room([900., 10.], &one()).above);
        assert!(!room([900., 984.], &one()).above);
        assert!(room([900., 985.], &one()).above);
        // The smaller screen ends sooner.
        assert!(room([2500., 660.], &two()).above);
    }

    #[test]
    fn words_never_cross_onto_the_next_screen() {
        assert_eq!(room([1870., 10.], &two()).reach()[1], 22.);
        assert_eq!(room([1926., 10.], &two()).reach()[0], 22.);
    }

    /// Where the open pill starts and ends, worked out from the field in it.
    fn pill(at: [f32; 2], your_turn: bool) -> [f32; 2] {
        let x = field(at, room(at, &one()), your_turn)[0];
        let start = x - PAD - if your_turn { YOUR_TURN } else { 0. };
        [start, x + FIELD + BUTTONS]
    }
    #[test]
    fn typing_is_centred_and_shifts_only_to_stay_on_the_screen() {
        for your_turn in [false, true] {
            let [start, end] = pill([900., 10.], your_turn);
            assert_eq!((start + end) / 2., 922.);
            assert_eq!(pill([6., 10.], your_turn)[0], 6.);
            assert_eq!(pill([1870., 10.], your_turn)[1], 1914.);
        }
    }

    #[test]
    fn the_window_holds_the_widest_pill_at_either_edge() {
        let [x, y, w, h] = window([900., 100.]);
        assert_eq!([x + w / 2., y + h / 2.], [922., 122.]);
        assert!(w / 2. >= PAD + YOUR_TURN + FIELD + BUTTONS - SKY / 2.);
        assert!(h / 2. >= SKY / 2. + GAP + PILL);
    }

    #[test]
    fn settings_never_cover_the_sky_or_its_words() {
        let size = [420., 550.];
        for y in 6..1031 {
            for x in [6., 500., 938., 1870.] {
                let at = [x, y as f32];
                let [px, py] = open(at, size, &one());
                assert!(px >= 6. && px + 420. <= 1914. && py >= 6. && py + 550. <= 1074.);
                let clear = |[ax, ay, aw, ah]: [f32; 4]| {
                    px >= ax + aw || px + 420. <= ax || py >= ay + ah || py + 550. <= ay
                };
                assert!(clear([x, at[1], SKY, SKY]), "covers the sky at {at:?}");
                let above = room(at, &one()).above;
                let words = at[1] + if above { -GAP - PILL } else { SKY + GAP };
                assert!(
                    clear([x - 28., words, 100., PILL]),
                    "covers the words at {at:?}"
                );
            }
        }
    }

    #[test]
    fn settings_are_smaller_on_a_short_screen_and_leave_the_sky_and_its_words_in_sight() {
        // Small laptops: 1366x768 at 125%, Full HD at 200%, and one that needs no change.
        for (w, h, smaller) in [
            (1093., 614., true),
            (960., 540., true),
            (1280., 720., false),
        ] {
            let screens = [screen("built-in", [0., 0., w, h])];
            for x in [6., (w - SKY) / 2., w - SKY - 6.] {
                for y in [6., h - SKY - 6.] {
                    let fit = fit([x, y], [420., 550.], &screens);
                    assert_eq!(fit < 1., smaller);
                    let size = [420., 550.].map(|v| v * fit);
                    let [_, top] = open([x, y], size, &screens);
                    let bottom = top + size[1];
                    if y < h / 2. {
                        assert!(top >= y + SKY + GAP + PILL && bottom <= h, "{w} {x}");
                    } else {
                        assert!(top >= 0. && bottom <= y - GAP - PILL, "{w} {x}");
                    }
                }
            }
        }
    }

    #[test]
    fn settings_beside_a_sky_in_a_corner_leave_its_buttons_in_sight() {
        // A small laptop at 125%.
        let screens = [screen("built-in", [0., 0., 1093., 614.])];
        let size = [420., 550.];
        for x in [6., 1093. - SKY - 6.] {
            for y in [6., 614. - SKY - 6.] {
                let [left, _] = open([x, y], size, &screens);
                let pill = if x < 500. {
                    [6., 226.]
                } else {
                    [1093. - 226., 1093. - 6.]
                };
                assert!(
                    left >= pill[1] || left + size[0] <= pill[0],
                    "{x} {y} {left}"
                );
            }
        }
    }

    #[test]
    fn a_question_never_covers_what_it_is_about() {
        for point in [[600., 500.], [3., 4.], [1910., 1070.], [900., 30.]] {
            let [x, y] = near(point, [300., 56.], &one());
            assert!(x >= 6. && x + 300. <= 1914. && y >= 6. && y + 56. <= 1074.);
            assert!(point[1] < y || point[1] > y + 56., "{point:?} is under {y}");
        }
    }

    #[test]
    fn a_note_without_a_place_goes_right_under_the_words() {
        assert_eq!(open([900., 10.], [200., 50.], &one()), [822., 108.]);
        assert_eq!(open([900., 1030.], [200., 50.], &one()), [822., 926.]);
    }
}
