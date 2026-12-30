//! Tells the late reports of our own moves from the person's. When it isn't clear, it's ours.
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

type Point = [f32; 2];
pub(crate) const LAG: Duration = Duration::from_millis(250);

/// What a desktop's word on where the mouse is says about who moved it.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Reports {
    /// Nothing. X11 names the device that moved it, and an app may move it too.
    Device,
    /// Hyprland answers with the place at this moment. Anywhere but ours is the person's.
    Exact,
    /// GNOME and Plasma report a place one or more video frames later, and round it. Two places in
    /// a row are often close enough for one report to match both. Plasma also slows the first move
    /// onto the shared screen, whose rectangle this is.
    Late {
        slowed: Option<[i32; 4]>,
    },
    /// Elsewhere on Wayland it can trail by several frames, or never come once screen capture
    /// switches to a software cursor. It counts only once a place of ours has come back.
    Unproven {
        missed: u8,
    },
    Proven,
    /// Three of our places never came back.
    Lost,
}

pub(crate) struct Trail {
    reports: Reports,
    /// Where the desktop says the mouse is now.
    pub seen: Option<Point>,
    /// The same, or where it was before it went out of sight.
    last: Option<Point>,
    /// Where we sent it lately.
    sent: VecDeque<(Point, Instant)>,
}

impl Trail {
    pub fn new(reports: Reports, seen: Option<Point>) -> Self {
        Self {
            reports,
            seen,
            last: seen,
            sent: VecDeque::new(),
        }
    }

    /// The screens changed, so no place means what it did.
    pub fn restart(&mut self) {
        let reports = match self.reports {
            Reports::Proven | Reports::Lost => Reports::Unproven { missed: 0 },
            other => other,
        };
        *self = Self::new(reports, None);
    }

    /// Whether the person's moves show up here.
    pub fn follows(&self) -> bool {
        match self.reports {
            Reports::Proven => true,
            Reports::Exact => self.seen.is_some(),
            _ => false,
        }
    }

    pub fn sent(&mut self, at: Point, now: Instant) {
        match self.reports {
            Reports::Late { .. } | Reports::Unproven { .. } | Reports::Proven => {
                self.sent.push_back((at, now));
            }
            Reports::Device | Reports::Exact | Reports::Lost => {}
        }
    }

    /// Whether a report means that the person moved the mouse. `aim` is where we hold it, and
    /// `devices` says whether the person's own can be read.
    pub fn taken(
        &mut self,
        report: Option<Point>,
        aim: Option<Point>,
        devices: bool,
        now: Instant,
    ) -> bool {
        self.forget(now);
        let before = std::mem::replace(&mut self.seen, report);
        let Some(at) = report else { return false };
        // Only a changed place can say anything. Reading the same one again tells us nothing.
        let changed = self.last.replace(at) != Some(at);
        let from = before.filter(|from| *from != at);
        match self.reports {
            Reports::Device => false,
            Reports::Exact => aim.or(before) != Some(at),
            Reports::Late { slowed } => from.is_some_and(|from| {
                let ours = |sent| {
                    close(sent, at) || slowed.is_some_and(|rect| crossing(rect, from, at, sent))
                };
                !aim.is_some_and(|aim| close(aim, at))
                    && !self.sent.iter().any(|(sent, _)| ours(*sent))
            }),
            Reports::Unproven { .. } | Reports::Proven | Reports::Lost => {
                let ours = aim == Some(at) || self.sent.iter().any(|(sent, _)| *sent == at);
                let foreign = changed && !ours && self.reports == Reports::Proven;
                if changed && self.sent.iter().any(|(sent, _)| *sent == at) {
                    self.reports = Reports::Proven;
                }
                foreign || (from.is_some() && aim.is_none() && !devices)
            }
        }
    }

    fn forget(&mut self, now: Instant) {
        while self
            .sent
            .front()
            .is_some_and(|(_, sent)| now.duration_since(*sent) > LAG)
        {
            self.sent.pop_front();
            if let Reports::Unproven { missed } = &mut self.reports {
                *missed += 1;
                if *missed == 3 {
                    self.reports = Reports::Lost;
                    self.sent.clear();
                }
            }
        }
    }
}

// Plasma may report a shortened first motion when crossing an output edge.
// Only the first position on the perpendicular into the new output can be
// intermediate. A button still requires confirmation at the actual target.
fn crossing(rect: [i32; 4], from: Point, at: Point, aim: Point) -> bool {
    (0..2).any(|i| {
        let lo = rect[i] as f32;
        let hi = lo + rect[i + 2] as f32;
        (at[1 - i] - aim[1 - i]).abs() <= 1.
            && ((from[i] < lo && (lo..=aim[i]).contains(&at[i]))
                || (from[i] >= hi && (aim[i]..hi).contains(&at[i])))
    })
}

pub(crate) fn close(a: Point, b: Point) -> bool {
    (a[0] - b[0]).abs() <= 1. && (a[1] - b[1]).abs() <= 1.
}

#[cfg(test)]
mod tests {
    use super::*;

    const UNPROVEN: Reports = Reports::Unproven { missed: 0 };

    #[test]
    fn late_positions_belong_to_the_glide() {
        let now = Instant::now();
        let aim = Some([2., 2.]);
        let mut t = Trail::new(UNPROVEN, Some([0., 0.]));
        t.sent([1., 1.], now);
        t.sent([2., 2.], now);
        assert!(!t.taken(Some([0., 0.]), aim, true, now));
        assert!(!t.follows());
        assert!(!t.taken(Some([1., 1.]), aim, true, now));
        assert!(t.follows());
        assert!(!t.taken(None, aim, true, now));
        assert!(!t.taken(Some([2., 2.]), aim, true, now));
    }

    #[test]
    fn a_very_late_report_of_our_last_place_is_not_the_person() {
        let now = Instant::now();
        let aim = Some([2., 2.]);
        let mut t = Trail::new(UNPROVEN, None);
        t.sent([1., 1.], now);
        t.sent([2., 2.], now);
        assert!(!t.taken(Some([1., 1.]), aim, true, now));
        let late = now + LAG * 2;
        assert!(!t.taken(Some([2., 2.]), aim, true, late));
        assert!(t.taken(Some([1., 1.]), aim, true, late));
    }

    #[test]
    fn foreign_position_interrupts_a_tracked_glide() {
        let now = Instant::now();
        let mut t = Trail::new(UNPROVEN, None);
        t.sent([1., 1.], now);
        assert!(!t.taken(Some([1., 1.]), Some([1., 1.]), true, now));
        t.sent([2., 2.], now);
        assert!(t.taken(Some([3., 3.]), Some([2., 2.]), true, now));
    }

    #[test]
    fn missing_reports_do_not_claim_takeover_support() {
        let now = Instant::now();
        let mut t = Trail::new(UNPROVEN, None);
        for n in 1..=3 {
            let step = now + Duration::from_secs(n);
            let at = [n as f32; 2];
            t.sent(at, step);
            assert!(!t.taken(None, Some(at), true, step + LAG + Duration::from_millis(1)));
        }
        let later = now + Duration::from_secs(4);
        let aim = Some([4., 4.]);
        assert!(!t.taken(None, aim, true, later));
        t.sent([4., 4.], later);
        assert!(!t.taken(Some([4., 4.]), aim, true, later));
        assert!(!t.follows());
    }

    #[test]
    fn without_readable_devices_any_move_of_an_idle_mouse_is_the_person() {
        let now = Instant::now();
        for (devices, taken) in [(false, true), (true, false)] {
            let mut t = Trail::new(UNPROVEN, Some([0., 0.]));
            assert!(!t.taken(Some([0., 0.]), None, devices, now));
            assert_eq!(t.taken(Some([5., 0.]), None, devices, now), taken);
        }
        let mut x11 = Trail::new(Reports::Device, Some([0., 0.]));
        assert!(!x11.taken(Some([5., 0.]), None, false, now));
    }

    #[test]
    fn hyprland_knows_at_once() {
        let now = Instant::now();
        let mut t = Trail::new(Reports::Exact, Some([0., 0.]));
        assert!(t.follows());
        assert!(!t.taken(Some([4., 4.]), Some([4., 4.]), true, now));
        assert!(t.taken(Some([4., 5.]), Some([4., 4.]), true, now));
        assert!(!t.taken(Some([4., 5.]), None, true, now));
    }

    #[test]
    fn barrier_feedback_is_only_the_first_motion_into_a_screen() {
        let rect = [1280, 0, 853, 480];
        let from = [640., 457.];
        let aim = [1408., 144.];
        let short = [1308., 144.];
        assert!(crossing(rect, from, short, aim));
        assert!(!close(short, aim));
        assert!(!crossing(rect, short, [1330., 144.], aim));
        assert!(!crossing(rect, from, [1308., 147.], aim));
        assert!(!crossing(rect, from, [1470., 144.], aim));
    }

    #[test]
    fn a_late_report_of_our_own_move_is_not_the_person() {
        let start = Instant::now();
        let t = |ms| start + Duration::from_millis(ms);
        let aim = Some([244., 276.]);
        let mut trail = Trail::new(Reports::Late { slowed: None }, Some([200., 277.]));
        // Neighbours in a slow curve, and a report of the first one that matches both.
        trail.sent([241., 277.], t(0));
        trail.sent([242., 276.], t(8));
        assert!(!trail.taken(Some([241., 277.]), aim, false, t(28)));
        trail.sent([244., 276.], t(40));
        assert!(!trail.taken(Some([242., 276.]), aim, false, t(45)));
        assert!(!trail.taken(Some([244., 276.]), aim, false, t(50)));
        // A place from long ago, and our last one, which stays ours.
        assert!(trail.taken(Some([241., 277.]), aim, false, t(300)));
        assert!(!trail.taken(Some([244., 276.]), aim, false, t(301)));
        // Somewhere we never sent it.
        assert!(trail.taken(Some([300., 200.]), aim, false, t(302)));
    }
}
