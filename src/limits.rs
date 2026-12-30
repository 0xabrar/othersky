//! Publish the same desktop coordinates used to place the two private surfaces.
//! Hands must not wait for an X round trip or a Rune transaction.
use othersky_core::Limits;
use std::{
    sync::{Arc, Mutex},
    time::Instant,
};

use crate::{DesktopPixels, outputs::unit};

/// Our windows are placed in points, and hands work in desktop pixels.
fn pixels(bounds: [f32; 4]) -> DesktopPixels {
    let unit = unit();
    DesktopPixels(bounds.map(|v| v * unit))
}

#[derive(Default)]
struct Regions {
    panel: Option<DesktopPixels>,
    opening: std::collections::VecDeque<DesktopPixels>,
    question: Option<DesktopPixels>,
    sky: Option<[i32; 2]>,
    settings: Option<DesktopPixels>,
    /// Where and when Skydive last pressed or let go of a mouse button.
    pressed: Option<([i32; 2], Instant)>,
}

#[derive(Default, Clone)]
pub struct Privacy(Arc<Mutex<Regions>>);
impl Privacy {
    pub fn move_sky(&self, at: [f32; 2]) {
        if let Ok(mut r) = self.0.lock() {
            r.sky = Some(at.map(|x| ((x + crate::place::SKY / 2.) * unit()).round() as i32));
        }
    }
    pub fn panel(&self, bounds: Option<[f32; 4]>) {
        if let Ok(mut r) = self.0.lock() {
            r.panel = bounds.map(pixels);
        }
    }
    // The controller can queue another opening before Rune handles the first one.
    pub fn opening(&self, bounds: [f32; 4]) {
        if let Ok(mut r) = self.0.lock() {
            r.opening.push_back(pixels(bounds));
        }
    }
    pub fn opened(&self) {
        if let Ok(mut r) = self.0.lock() {
            r.opening.pop_front();
        }
    }
    /// Where the settings card is, on any of its pages.
    pub fn settings(&self, bounds: Option<[f32; 4]>) {
        if let Ok(mut r) = self.0.lock() {
            r.settings = bounds.map(pixels);
        }
    }
    /// When Skydive last pressed at this point of the desktop, if its last press was there.
    pub fn pressed(&self, at: [f32; 2]) -> Option<Instant> {
        /// Scales round differently, and no button is this small.
        const NEAR: f32 = 6.;
        let (point, when) = self.0.lock().ok()?.pressed?;
        [0, 1]
            .iter()
            .all(|&i| (point[i] as f32 / unit() - at[i]).abs() <= NEAR)
            .then_some(when)
    }
    pub fn question(&self, bounds: Option<[f32; 4]>) {
        if let Ok(mut r) = self.0.lock() {
            r.question = bounds.map(pixels);
        }
    }
}
fn inside(point: [i32; 2], DesktopPixels([a, b, w, h]): DesktopPixels) -> bool {
    let [x, y] = point.map(|v| v as f32);
    x >= a && y >= b && x < a + w && y < b + h
}
impl Limits for Privacy {
    fn sky(&self) -> Option<[i32; 2]> {
        self.0.lock().ok()?.sky
    }
    fn private_at(&self, point: [i32; 2]) -> bool {
        let Ok(r) = self.0.lock() else { return true };
        [r.panel, r.question]
            .into_iter()
            .flatten()
            .chain(r.opening.iter().copied())
            .any(|bounds| inside(point, bounds))
    }
    fn settings_at(&self, point: [i32; 2]) -> bool {
        self.0
            .lock()
            .is_ok_and(|r| r.settings.is_some_and(|bounds| inside(point, bounds)))
    }
    fn pressing(&self, point: [i32; 2]) {
        if let Ok(mut r) = self.0.lock() {
            r.pressed = Some((point, Instant::now()));
        }
    }
    fn private_keys(&self) -> bool {
        match self.0.lock() {
            Ok(r) => r.panel.is_some() || !r.opening.is_empty() || r.question.is_some(),
            Err(_) => true,
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    #[test]
    fn only_current_regions_are_private() {
        let ui = Privacy::default();
        let hands = ui.clone();
        assert!(!hands.private_keys());
        ui.move_sky([45., 68.]);
        assert_eq!(hands.sky(), Some([67, 90]));
        ui.panel(Some([22., 4., 120., 40.]));
        assert!(hands.private_at([22, 4]));
        assert!(!hands.private_at([142, 4]));
        ui.question(Some([5., 2., 10., 20.]));
        ui.panel(Some([500., 6., 40., 40.]));
        assert!(!hands.private_at([22, 4]));
        ui.panel(None);
        assert!(hands.private_at([9, 7]));
        assert!(hands.private_keys());
        ui.question(None);
        assert!(!hands.private_keys());

        ui.settings(Some([200., 200., 420., 550.]));
        assert!(hands.settings_at([210, 210]) && !hands.private_at([210, 210]));
        ui.settings(None);
        assert!(!hands.settings_at([210, 210]));
        // Beside a button is not on it.
        assert!(ui.pressed([400., 90.]).is_none());
        hands.pressing([400, 90]);
        assert!(ui.pressed([402., 88.]).is_some());
        assert!(ui.pressed([430., 90.]).is_none());
    }

    #[test]
    #[ignore = "run with crates/hands/tests/places.sh"]
    fn private_windows() -> anyhow::Result<()> {
        let display = std::env::var("PLACES_DISPLAY")?;
        assert_eq!(display, std::env::var("DISPLAY")?);
        assert!(display.trim_start_matches(':').parse::<u32>()? >= 10000);
        crate::start()
    }

    pub(crate) fn start(bus: crate::Bus, privacy: Privacy, app: rune::AppHandle<()>) {
        std::thread::spawn(move || {
            // Rune exits the process on quit, so report the probe result here.
            if let Err(error) = probe(bus, privacy) {
                eprintln!("{error}");
            } else {
                eprintln!("private windows passed");
            }
            app.quit();
        });
    }

    fn probe(bus: crate::Bus, privacy: Privacy) -> anyhow::Result<()> {
        use crate::Msg;
        use othersky_core::{Action, Axis, Button, Event, OffLimits, Pace, Phase, Question};
        use othersky_hands::{Hands, Miss};
        use std::{
            sync::atomic::AtomicBool,
            thread,
            time::{Duration, Instant},
        };
        use x11rb::{connection::Connection, protocol::xproto::*};
        let left: i32 = std::env::var("PLACES_LEFT")?.parse()?;
        let (c, n) = x11rb::connect(None)?;
        let root = c.setup().roots[n].root;
        let layout = crate::answers::desktop((left + 1280) as u32, 960);
        let mut hands = Hands::open(std::sync::Arc::new(privacy.clone()))?;
        let window = |title: &str, ready: &dyn Fn([i32; 4]) -> bool| -> anyhow::Result<[i32; 4]> {
            let start = Instant::now();
            loop {
                for id in c.query_tree(root)?.reply()?.children {
                    if c.get_window_attributes(id)?.reply()?.map_state != MapState::VIEWABLE
                        || c.get_property(false, id, AtomEnum::WM_NAME, AtomEnum::ANY, 0, 64)?
                            .reply()?
                            .value
                            != title.as_bytes()
                    {
                        continue;
                    }
                    let g = c.get_geometry(id)?.reply()?;
                    let p = c.translate_coordinates(id, root, 0, 0)?.reply()?;
                    let bounds = [
                        i32::from(p.dst_x),
                        i32::from(p.dst_y),
                        i32::from(g.width),
                        i32::from(g.height),
                    ];
                    if bounds[2] > 1 && ready(bounds) {
                        eprintln!("{title} {bounds:?}");
                        return Ok(bounds);
                    }
                    anyhow::ensure!(
                        start.elapsed().as_secs() < 5,
                        "{title} wrong geometry {bounds:?}"
                    );
                }
                anyhow::ensure!(start.elapsed().as_secs() < 20, "{title} missing");
                thread::sleep(Duration::from_millis(30));
            }
        };
        let mut blocked = |title: &str, x: i32, y: i32| -> anyhow::Result<()> {
            thread::sleep(Duration::from_millis(300));
            let start = Instant::now();
            loop {
                let child = c
                    .translate_coordinates(root, root, x as i16, y as i16)?
                    .reply()?
                    .child;
                if child != 0
                    && c.get_property(false, child, AtomEnum::WM_NAME, AtomEnum::ANY, 0, 64)?
                        .reply()?
                        .value
                        == title.as_bytes()
                {
                    break;
                }
                anyhow::ensure!(
                    start.elapsed().as_secs() < 5,
                    "point outside {title} input region at {x} {y}"
                );
                thread::sleep(Duration::from_millis(30));
            }
            let at = [Axis::At(x as f32), Axis::At(y as f32)];
            for action in [
                Action::Click {
                    at,
                    button: Button::Left,
                    times: 1,
                },
                Action::Drag {
                    from: at,
                    to: Some([Axis::At((x + 1) as f32), at[1]]),
                    button: Button::Left,
                },
                Action::Scroll {
                    at,
                    right: 0,
                    down: 1,
                },
                Action::Press("return".into()),
                Action::Type("test".into()),
            ] {
                let result = hands.run(&action, &layout, Pace::Fastest, &AtomicBool::new(true));
                anyhow::ensure!(
                    matches!(result, Err(Miss::OffLimits(OffLimits::JustYou))),
                    "unprotected {action:?} at {x} {y}: {result:?}"
                );
            }
            Ok(())
        };
        let dpi: i32 = std::env::var("PLACES_DPI")?.parse()?;
        let px = |points: i32| points * dpi / 96;
        let near = |a: [i32; 4], b: [i32; 4]| a.iter().zip(b).all(|(a, b)| (a - b).abs() <= 1);
        let sky = window("Othersky sky", &|_| true)?;
        bus.send(Msg::Help(7)).ok();
        let [x, y, w, _] = window("Othersky settings", &|_| true)?;
        blocked("Othersky settings", x + w / 2, y + w / 3)?;
        // The card is smaller where a high scale leaves too little height for it.
        let card = |v: i32| v * w / 480;
        blocked("Othersky settings", x + card(380), y + card(270))?;
        bus.send(Msg::Help(8)).ok();
        let [x, y, w, h] = window("Othersky settings", &|_| true)?;
        blocked("Othersky settings", x + w / 3, y + h / 5)?;
        blocked("Othersky settings", x + card(380), y + card(114))?;
        anyhow::ensure!(
            x + card(30) >= left
                && y + card(24) >= 0
                && x + card(450) <= left + 1280
                && y + card(574) <= 960,
            "account beyond the screen"
        );
        if dpi == 96 {
            anyhow::ensure!(
                [x, y, w, h] == [left + 400, 83, 480, 630] && sky[1] == -76,
                "account position"
            );
        }
        anyhow::ensure!(
            near(sky, [left + 640 - px(440), sky[1], px(880), px(214)]),
            "sky position"
        );
        bus.send(Msg::Type).ok();
        // X11 can report the field's new size before moving it out of the old settings position.
        let field = [left + 640 - px(155), sky[1] + px(140), px(196), px(32)];
        let [x, y, w, h] = window("Othersky settings", &|r| near(r, field))?;
        blocked("Othersky settings", x + w - px(4), y + h / 2)?;
        // Skydive only asks and draws while it is on.
        bus.send(Msg::Event(Event::Phase(Phase::Connecting))).ok();
        bus.send(Msg::Event(Event::Ask(Question {
            id: "q".into(),
            title: "Continue?".into(),
            detail: String::new(),
            about: None,
        })))
        .ok();
        let [x, y, w, h] = window("Othersky reply", &|_| true)?;
        blocked("Othersky reply", x + w - px(80), y + h / 2)?;
        blocked("Othersky reply", x + w - px(175), y + h / 2)?;
        anyhow::ensure!(
            (x + w / 2 - left - 640).abs() <= 1 && (y - sky[1] - px(155)).abs() <= 1,
            "question position"
        );
        bus.send(Msg::Event(Event::AskOver("q".into()))).ok();
        bus.send(Msg::Problem("Notice".into(), 0)).ok();
        anyhow::ensure!(
            near(
                window("Othersky notice", &|r| r[2] == px(480))?,
                [left + 640 - px(240), sky[1] + px(163), px(480), px(104)]
            ),
            "notice position"
        );
        bus.send(Msg::Event(Event::Draw(othersky_core::Draw::Text {
            text: "Answer".into(),
            at: None,
            label: false,
            size: None,
            colour: None,
        })))
        .ok();
        anyhow::ensure!(
            window("Othersky ink", &|r| r[2] == left + 1280)? == [0, 0, left + 1280, 960],
            "ink position"
        );
        bus.send(Msg::Event(Event::PointerAt([320., 460.]))).ok();
        let [x, y, w, h] = window("Othersky pointer", &|r| r[2] == px(124))?;
        anyhow::ensure!(
            (x + w / 2 - 320).abs() <= 1 && (y + h / 2 - 460).abs() <= 1,
            "pointer position"
        );
        Ok(())
    }
}
