//! Where the sky is, and the screens around it.
use super::Ui;
use crate::{
    keys::Keys,
    outputs,
    place::{self, Room, SKY, Screen},
    settings::{Place, Settings},
};
use anyhow::Result;

/// Before places had a screen they were measured across the whole desktop. The first place of
/// all still has no screen, and belongs on the main one.
fn with_screen(saved: &Place, size: [f32; 2], screens: &[Screen]) -> Place {
    let first = Settings::default().sky;
    if !saved.display.is_empty() || (saved.x, saved.y) == (first.x, first.y) {
        return saved.clone();
    }
    let at = [
        ((size[0] - SKY) * saved.x).round(),
        ((size[1] - SKY) * saved.y).round(),
    ];
    place::remember(place::drag(at, [0.; 2], screens), screens).unwrap_or(saved.clone())
}

pub(super) struct Spot {
    pub(super) screens: Vec<Screen>,
    /// All screens together.
    pub(super) size: [f32; 2],
    /// The sky's top left.
    pub(super) at: [f32; 2],
    pub(super) room: Room,
    /// Where in the sky the pointer took hold.
    pub(super) grab: [f32; 2],
    /// The place the person chose. It stays theirs while its screen is unplugged.
    chosen: Place,
    primary: crate::Primary,
}
impl Spot {
    pub(super) fn new(keys: &Keys, saved: &Place) -> Result<Self> {
        let (size, screens) = outputs::screens(keys.x11())?;
        let chosen = with_screen(saved, size, &screens);
        let at = place::settle(&chosen, None, &screens);
        Ok(Self {
            room: place::room(at, &screens),
            screens,
            size,
            at,
            grab: [0.; 2],
            chosen,
            primary: crate::Primary::current(),
        })
    }
    /// Looks at the screens again. True when something changed and the sky may have moved.
    /// While Skydive is on, the sky stays on its screen even if its chosen one comes back.
    pub(super) fn refresh(&mut self, keys: &Keys, on: bool) -> Result<bool> {
        let (size, screens) = outputs::screens(keys.x11())?;
        let primary = crate::Primary::current();
        if screens == self.screens && size == self.size && primary == self.primary {
            return Ok(false);
        }
        self.primary = primary;
        self.moved(size, screens, on);
        Ok(true)
    }
    fn moved(&mut self, size: [f32; 2], screens: Vec<Screen>, on: bool) {
        let now = on
            .then(|| place::remember(self.at, &self.screens))
            .flatten();
        self.at = place::settle(
            now.as_ref().unwrap_or(&self.chosen),
            Some(self.at),
            &screens,
        );
        (self.screens, self.size) = (screens, size);
    }
    /// The sky's chosen screen is gone. An empty name means the main one.
    pub(super) fn away(&self) -> bool {
        let chosen = &self.chosen.display;
        !chosen.is_empty() && !self.screens.iter().any(|s| s.id == *chosen)
    }
    /// Back to the chosen place, if its screen returned while the sky was elsewhere.
    pub(super) fn home(&mut self) -> bool {
        let away = place::remember(self.at, &self.screens)
            .is_some_and(|now| now.display != self.chosen.display);
        if away && self.screens.iter().any(|s| s.id == self.chosen.display) {
            self.at = place::settle(&self.chosen, Some(self.at), &self.screens);
            return true;
        }
        false
    }
    pub(super) fn drag(&mut self, pointer: [f32; 2], preview: bool) -> [f32; 2] {
        // A Wayland grab reports every sample relative to the surface that
        // took the press. Move only its image until the button comes up.
        let target = place::drag(pointer, self.grab, &self.screens);
        if !preview {
            self.at = target;
        }
        target
    }
    /// The place to save after the person let go.
    pub(super) fn choose(&mut self) -> Place {
        if let Some(place) = place::remember(self.at, &self.screens) {
            self.chosen = place
        }
        self.chosen.clone()
    }
    pub(super) fn follow(&self, ui: &Ui) {
        ui.privacy.move_sky(self.at);
        let [x, y, w, h] = place::window(self.at);
        outputs::place(&ui.sky, [x, y, w, h]);
    }
    /// The sky has come to rest, so what hangs on it finds its place again.
    pub(super) fn rest(&mut self, ui: &Ui) {
        self.room = place::room(self.at, &self.screens);
        self.follow(ui);
        // Mapping a new layer during a press takes keyboard focus away from the
        // sky on Sway. Keep the empty preview ready on the sky's current output.
        if let Some(image) = &ui.drag_image {
            crate::sky::follow(image, self.at);
        }
        let (at, screens) = (self.at, self.screens.clone());
        ui.ink.update(move |s, _| s.anchor(at, screens));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screens() -> Vec<Screen> {
        [("left", 0.), ("right", 1920.)]
            .map(|(id, x)| Screen {
                id: id.into(),
                area: [x, 0., 1920., 1080.],
            })
            .into()
    }
    #[test]
    fn a_place_saved_before_screens_had_names_is_where_it_was() {
        let size = [3840., 1080.];
        let old = Place {
            x: 2900. / (3840. - 44.),
            y: 500. / (1080. - 44.),
            display: String::new(),
        };
        let place = with_screen(&old, size, &screens());
        assert_eq!(place.display, "right");
        assert_eq!(place::settle(&place, None, &screens()), [2900., 500.]);
    }
    #[test]
    fn the_first_place_is_the_top_of_the_main_screen() {
        let first = with_screen(&Settings::default().sky, [3840., 1080.], &screens());
        assert_eq!(place::settle(&first, None, &screens()), [938., 10.]);
    }

    #[test]
    fn the_sky_waits_on_the_laptop_until_it_is_off() {
        // The monitor is on the left, so the laptop's place on the desktop shifts too.
        let laptop = |x| Screen {
            id: "laptop".into(),
            area: [x, 0., 1920., 1080.],
        };
        let monitor = Screen {
            id: "monitor".into(),
            area: [0., 0., 2560., 1440.],
        };
        let both = vec![laptop(2560.), monitor];
        let at = [600., 30.];
        let mut d = Spot {
            at,
            room: place::room(at, &both),
            chosen: place::remember(at, &both).unwrap(),
            screens: both.clone(),
            size: [4480., 1440.],
            grab: [0.; 2],
            primary: crate::Primary::current(),
        };
        d.moved([1920., 1080.], vec![laptop(0.)], true);
        assert!(!d.home());
        assert_eq!(d.at, [600., 30.]);
        // It was started on the laptop, and then the monitor came back.
        d.moved([4480., 1440.], both.clone(), true);
        assert_eq!(d.at, [3160., 30.]);
        assert!(d.home());
        assert_eq!(d.at, [600., 30.]);
        assert!(!d.home());
        // Turned off all along, it goes straight back.
        d.moved([1920., 1080.], vec![laptop(0.)], false);
        d.moved([4480., 1440.], both, false);
        assert_eq!(d.at, [600., 30.]);
    }

    #[test]
    fn late_motion_keeps_the_grab_surface_origin_until_drop() {
        let screens = screens();
        let at = [600., 30.];
        let mut d = Spot {
            at,
            room: place::room(at, &screens),
            screens,
            size: [3840., 1080.],
            grab: [22., 22.],
            chosen: Settings::default().sky,
            primary: crate::Primary::current(),
        };
        // The compositor measured all three positions from the original surface.
        for (dx, dy, preview) in [(100., 40., true), (1300., 250., true), (1500., 300., false)] {
            let [x, y, w, h] = place::window(d.at);
            let target = d.drag([x + w / 2. + dx, y + h / 2. + dy], preview);
            assert_eq!(target, [at[0] + dx, at[1] + dy]);
        }
        assert_eq!(d.at, [2100., 330.]);
        assert_eq!(d.choose().display, "right");
    }
}
