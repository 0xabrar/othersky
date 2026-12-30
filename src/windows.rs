//! Our windows: opening, placing and focusing them. Nothing here decides whether something should
//! be open. It is the only part that reads what is odd about windows on a desktop.
mod spot;

use crate::{
    answers::Sheet,
    answers_windows::Ink,
    app::{Look, Pane},
    curtain,
    keys::{Keys, Recorder, State},
    limits::Privacy,
    notice::Notice,
    outputs,
    panel::Panel,
    place::{self, Room, Screen},
    pointer::Pointer,
    question,
    settings::{Place, Settings},
    sky::{self, DragImage, Sky},
    state::Mood,
};
use anyhow::Result;
use othersky_core::{Draw, Layout, Question};
use othersky_desktops::{Drag, Field, Keyboard, Picker, Quirks, Windows};
use rune::{AppHandle, OverlayHandle};
use spot::Spot;
use std::time::Instant;

const SETTINGS: [f32; 2] = [420., 550.];

pub struct Ui {
    pub quirks: &'static Quirks,
    pub app: AppHandle<()>,
    pub sky: OverlayHandle<Sky>,
    pub drag_image: Option<DragImage>,
    pub panel: OverlayHandle<Panel>,
    pub notice: OverlayHandle<Notice>,
    pub note: OverlayHandle<question::Prompt>,
    pub privacy: Privacy,
    pub ink: Ink,
    /// None where the normal arrow is the only one.
    pub pointer: Option<Pointer>,
}

pub struct OurWindows {
    pub ui: Ui,
    spot: Spot,
    pane: Pane,
    /// How the picture Skydive gets lies on the desktop.
    layout: Option<Layout>,
    /// The size of a question that hangs on the sky, not on what it asks about.
    hanging: Option<[f32; 2]>,
    /// Where the typing field's window is.
    entry: Option<[f32; 4]>,
    /// The window that had the keyboard before ours.
    focus: u32,
    kwin_focus: Option<othersky_hands::KwinFocus>,
    /// What the sky was told last, and whether it is on the screen.
    told: Option<(Look, Room)>,
    shown: bool,
}
impl OurWindows {
    pub fn new(ui: Ui, keys: &Keys, sky: &Place) -> Result<Self> {
        let mut new = Self {
            spot: Spot::new(keys, sky)?,
            ui,
            pane: Pane::Closed,
            layout: None,
            hanging: None,
            entry: None,
            focus: 0,
            kwin_focus: None,
            told: None,
            shown: false,
        };
        new.place_ink();
        new.spot.rest(&new.ui);
        new.carry_along();
        Ok(new)
    }
    pub fn screens(&self) -> Vec<Screen> {
        self.spot.screens.clone()
    }

    /// Brings the sky in line with what is true. `snap` lands the words at once, for shortcuts and
    /// for turning on and off.
    pub fn show(&mut self, look: Look, snap: bool, shows: bool) {
        self.place_entry(look.mood == Mood::YourTurn);
        let next = (look, self.spot.room);
        if self.told.as_ref() != Some(&next) {
            self.told = Some(next.clone());
            let (look, room) = next;
            self.ui.sky.update(move |s, tx| {
                s.mood = look.mood;
                s.hears = look.hears;
                s.task = look.task;
                s.muted = look.muted;
                s.typing = look.pane == Pane::Entry;
                s.settings = look.pane == Pane::Settings;
                s.reveal = look.reveal;
                s.room = room;
                s.voice = look.voice;
                s.speaking = look.speaking;
                s.notes = look.notes;
                s.snap = snap;
                if snap { tx.instant() } else { tx.animated() }
            });
        }
        if self.shown != shows {
            self.shown = shows;
            if shows {
                self.ui.sky.show()
            } else {
                self.ui.sky.hide()
            }
        }
    }

    /// Why the sky can't be drawn. It stays that way once it is hidden again. A window that only
    /// went with its screen gives no reason, and comes back.
    pub fn unseen(&self) -> Option<String> {
        (self.ui.sky.availability() == rune::Availability::Unavailable)
            .then(|| self.ui.sky.failure())
            .flatten()
    }
    /// Whether the sky is really there. Until its first frame nobody can say.
    pub fn sky_is_there(&self) -> bool {
        self.ui.sky.availability() == rune::Availability::Available
    }

    /// The keyboard goes back to the app the person was in, and then the next click on the sky
    /// takes it again.
    pub fn give_back_keys(&self) {
        if let Field::InSky(Keyboard::TakenByClicks) = self.ui.quirks.field {
            self.ui.sky.release_keys();
            let sky = self.ui.sky.clone();
            self.ui.sky.after_presented(move |s, _, _| {
                if !s.typing {
                    sky.request_keys()
                }
            });
        }
    }
    /// Whether something of ours in the window of the settings has the keyboard.
    pub fn have_keys(&self, keys: &Keys) -> bool {
        keys.focus().is_some_and(|w| keys.is_panel(w))
    }
    /// While the person presses new keys, none of them should do anything else.
    pub fn hold_shortcuts(&self, on: bool) {
        if self.ui.quirks.field.in_sky() {
            self.ui.panel.set_inhibit_shortcuts(on)
        }
    }
    /// Makes the desktop see what is under the mouse again, where it has to be told.
    pub fn nudge(&self) {
        if let Some(nudge) = self.ui.quirks.nudge {
            nudge()
        }
    }

    pub fn open(
        &mut self,
        keys: &Keys,
        [from, to]: [Pane; 2],
        page: usize,
        prefs: &Settings,
        answering: bool,
        on: bool,
    ) {
        let (card, fit) = self.settings_card();
        if to == Pane::Settings && Panel::private(page) {
            self.ui.privacy.opening(card);
        }
        // Hiding a window whose keyboard comes late would hand it back to the app behind while the
        // new one opens.
        let late = self.ui.quirks.field.late();
        self.leave(keys, from, late.is_some());
        self.pane = to;
        self.focus = keys.focus().unwrap_or(0);
        let entry = to == Pane::Entry;
        let mut above = false;
        let mut origin = [0.; 2];
        if entry {
            // The next `show` finds its place.
            self.entry = None;
            if let Field::InSky(keyboard) = self.ui.quirks.field {
                self.open_in_sky(keyboard, answering);
                return;
            }
        } else {
            above = card[1] + card[3] <= self.spot.at[1];
            origin = self.settings_window();
            outputs::place(
                &self.ui.panel,
                [origin[0], origin[1], 480. * fit, 630. * fit],
            );
        }
        let prefs = prefs.clone();
        let other_screen = matches!(self.ui.quirks.picker, Picker::Desktop(_))
            && (on || othersky_portal::remembered());
        curtain::open(&self.ui.panel, move |s, tx| {
            s.other_screen = other_screen;
            s.origin = origin;
            s.fit = if entry { 1. } else { fit };
            s.open(prefs, entry, page);
            s.above = above;
            if entry {
                s.input.as_mut().unwrap().open(answering);
            }
            if let Some(here) = late {
                s.wait_for_keys(here, tx);
            } else if entry {
                tx.focus("entry", false)
            }
        });
        // Key requests must follow the show, including when both wait for a frame.
        let panel = self.ui.panel.clone();
        self.ui.panel.update_if(move |_, _| {
            if late.is_some() {
                // Mutter selects XI_FocusIn on override-redirect windows only after MapNotify.
                let focus = panel.clone();
                panel.after_presented(move |s, _, _| {
                    if s.waiting_for_keys() {
                        focus.request_keys();
                    }
                });
            } else {
                panel.request_keys();
            }
            false
        });
    }
    fn open_in_sky(&mut self, keyboard: Keyboard, answering: bool) {
        if keyboard == Keyboard::WhileTyping {
            self.kwin_focus = othersky_hands::kwin_focus();
            self.ui.sky.request_keys();
        }
        let nudge = self.ui.quirks.nudge.is_some();
        self.ui.sky.update(move |s, tx| {
            s.input.as_mut().unwrap().open(answering);
            s.typing = true;
            if s.focused {
                tx.focus("entry", false)
            } else if nudge {
                let _ = s.bus.send(crate::Msg::Nudge);
            }
        });
    }
    pub fn close(&mut self, keys: &Keys, from: Pane) {
        self.leave(keys, from, false)
    }
    /// `reuse` leaves the window up for what opens next.
    fn leave(&mut self, keys: &Keys, from: Pane, reuse: bool) {
        self.pane = Pane::Closed;
        if from == Pane::Closed {
            return;
        }
        if from == Pane::Entry
            && let Field::InSky(keyboard) = self.ui.quirks.field
        {
            self.ui.sky.update(|s, _| s.typing = false);
            self.ui.privacy.panel(None);
            match keyboard {
                Keyboard::WhileTyping => {
                    self.ui.sky.release_keys();
                    self.kwin_focus = None;
                }
                Keyboard::TakenByClicks => self.give_back_keys(),
            }
        } else if !reuse {
            let restore = self.have_keys(keys);
            let panel = self.ui.panel.clone();
            curtain::close(&self.ui.panel);
            if restore {
                keys.restore(self.focus)
            }
            self.ui.panel.update(move |s, _| {
                panel.release_keys();
                s.select(0);
            });
        }
    }
    /// The typing field lies in the pill, so it goes where the pill makes room for it.
    fn place_entry(&mut self, your_turn: bool) {
        let place = place::field(self.spot.at, self.spot.room, your_turn);
        if self.pane != Pane::Entry || self.entry == Some(place) {
            return;
        }
        self.entry = Some(place);
        if self.ui.quirks.field.in_sky() {
            self.ui.privacy.panel(Some(place));
            return;
        }
        self.ui.privacy.opening(place);
        self.ui.panel.update(move |s, _| {
            s.privacy.panel(Some(place));
            s.privacy.opened();
        });
        outputs::place(&self.ui.panel, place);
    }
    /// Takes away what was typed and not sent.
    pub fn clear_typed(&self) {
        if self.ui.quirks.field.in_sky() {
            self.ui
                .sky
                .update(|s, _| s.input.as_mut().unwrap().query.clear());
        } else {
            self.ui
                .panel
                .update(|s, _| s.input.as_mut().unwrap().query.clear());
        }
    }

    /// Where the settings card opens, and how much of its full size a short screen leaves it.
    fn settings_card(&self) -> ([f32; 4], f32) {
        let fit = place::fit(self.spot.at, SETTINGS, &self.spot.screens);
        let [w, h] = SETTINGS.map(|v| v * fit);
        let [x, y] = place::open(self.spot.at, [w, h], &self.spot.screens);
        ([x, y, w, h], fit)
    }
    /// The top left of the window the card is in. Its shadow needs the room around it.
    pub fn settings_window(&self) -> [f32; 2] {
        let ([x, y, ..], fit) = self.settings_card();
        [x - 30. * fit, y - 24. * fit]
    }
    pub fn sky_window(&self) -> [f32; 2] {
        let [x, y, ..] = place::window(self.spot.at);
        [x, y]
    }
    /// When Skydive last pressed at this point of a window, if its last press was there.
    pub fn pressed(&self, window: [f32; 2], at: [f32; 2]) -> Option<Instant> {
        self.ui.privacy.pressed(outputs::on_desktop(window, at))
    }

    /// The rows show the shortcuts, unless new keys are being chosen. `new` are the rows whose keys
    /// were just taken.
    pub fn show_shortcuts(&self, keys: &Keys, choosing: bool, new: [bool; 2]) {
        let shortcuts = keys.shortcuts.shown.clone();
        self.ui.panel.update(move |s, tx| {
            s.shortcuts = shortcuts;
            if !choosing {
                s.rest(new)
            }
            tx.animated()
        })
    }
    pub fn show_recording(&self, recorder: Recorder) {
        self.ui.panel.update(move |s, tx| {
            s.record(&recorder);
            tx.animated()
        })
    }
    pub fn show_login(&self, state: State) {
        self.ui.panel.update(move |s, tx| {
            s.login = state;
            tx.animated()
        })
    }

    pub fn notice(&self, message: String, page: usize) {
        let (window, above, middle) = self.notice_window();
        outputs::place(&self.ui.notice, window);
        curtain::open(&self.ui.notice, move |s, _| {
            s.message = message;
            s.page = page;
            s.above = above;
            s.middle = middle
        })
    }
    pub fn hide_notice(&self) {
        if self.notice_stays() {
            curtain::empty(&self.ui.notice)
        } else {
            curtain::close(&self.ui.notice)
        }
    }
    fn notice_stays(&self) -> bool {
        self.ui.quirks.field.loses_keys()
    }
    fn notice_window(&self) -> ([f32; 4], bool, f32) {
        let mut at = self.spot.at;
        if self.pane == Pane::Settings {
            // Aim at the space beside the card, leaving its heading and back button clear.
            let (card, _) = self.settings_card();
            let [left, right] = self.spot.room.sides;
            let centre = at[0] + place::SKY / 2.;
            let gap = place::GAP + crate::notice::CARD[0] / 2.;
            let aim = if left > right {
                (card[0] - gap).max(centre - left + place::SKY / 2.)
            } else {
                (card[0] + card[2] + gap).min(centre + right - place::SKY / 2.)
            };
            at[0] = aim - place::SKY / 2.;
        }
        Notice::window(at, &self.spot.screens)
    }

    pub fn ask(&mut self, q: Question, tab: bool, reply_size: u8) {
        let words = question::words(&q.title, tab);
        let size = question::type_size(reply_size.into());
        let (at, place) = self.place_question(q.about, question::size(&words, size));
        self.hanging = place.tail.is_none().then_some(place.size);
        let window = question::window(at, place.size);
        self.ui.privacy.question(Some(window));
        outputs::place(&self.ui.note, window);
        curtain::open(&self.ui.note, move |s, _| {
            s.begin();
            s.id = q.id;
            s.words = words;
            s.size = size;
            s.place = place;
            s.origin = [window[0], window[1]];
        })
    }
    /// At the thing Skydive says it is about, and otherwise by the sky without a tail.
    fn place_question(
        &self,
        about: Option<[f32; 2]>,
        size: [f32; 2],
    ) -> ([f32; 2], question::Spot) {
        let screens = &self.spot.screens;
        if let Some(point) = about.and_then(|p| self.on_desktop(p)) {
            let point = point.map(|v| v / outputs::unit());
            let at = place::near(point, size, screens);
            let spot = question::Spot::about(size, at, point);
            if spot.tail.is_some() {
                return (at, spot);
            }
        }
        let at = place::open(self.spot.at, size, screens);
        (at, question::Spot { size, tail: None })
    }
    pub fn put_away(&mut self, yes: bool) {
        self.hanging = None;
        self.ui.note.update(move |s, tx| s.leave(yes, tx));
        self.ui.privacy.question(None)
    }

    pub fn layout(&mut self, layout: Layout) {
        self.layout = Some(layout.clone());
        let layout = outputs::in_points(layout);
        self.ui.ink.update(move |s, _| s.layout(layout))
    }
    /// The next connection brings its own picture.
    pub fn disconnect(&mut self) {
        self.pointer(|p| p.leave());
        self.layout = None
    }
    pub fn pointer(&self, then: impl FnOnce(&Pointer)) {
        if let Some(pointer) = &self.ui.pointer {
            then(pointer)
        }
    }
    /// Our pointer, with a point of the shared picture in the desktop's own pixels.
    pub fn point(&self, at: [f32; 2], then: impl FnOnce(&Pointer, [f32; 2])) {
        if let Some(at) = self.on_desktop(at) {
            self.pointer(|p| then(p, at))
        }
    }
    fn on_desktop(&self, point: [f32; 2]) -> Option<[f32; 2]> {
        match &self.layout {
            Some(layout) => layout.to_desktop(point),
            None => Some(point),
        }
    }

    /// Changes what is drawn on the screens, and shows it.
    pub fn draw(&mut self, change: impl FnOnce(&mut Sheet) + Send + 'static) {
        self.ui.ink.open(change)
    }
    pub fn clear_ink(&mut self) {
        self.ui.ink.close();
        self.ui.ink.update(|s, _| {
            s.draw(&Draw::Clear);
            s.plan(None)
        })
    }
    /// The dismiss button comes to the note under the pointer.
    pub fn hover(&self, at: [f32; 2]) {
        self.ui.ink.update(move |s, tx| {
            s.hover(at);
            tx.animated()
        })
    }
    fn place_ink(&mut self) {
        let ui = &mut self.ui;
        ui.ink.place(&ui.app, &self.spot.screens, self.spot.size);
        if ui.quirks.drag == Drag::Painted {
            let preview = ui.ink.preview();
            ui.drag_image = Some(preview.clone());
            ui.sky.update(move |s, _| s.drag_image = Some(preview));
        }
    }

    /// Looks at the screens again. True when something changed and the sky may have moved.
    pub fn replugged(&mut self, keys: &Keys, on: bool) -> Result<bool> {
        self.spot.refresh(keys, on)
    }
    /// Everything finds its place among the new screens.
    pub fn rearrange(&mut self, show_sky: bool) {
        self.place_ink();
        self.spot.rest(&self.ui);
        // Removing a Wayland output also closes the layer surface it owned.
        if show_sky && self.ui.quirks.windows != Windows::Pixels {
            self.ui.sky.show();
        }
        self.carry_along()
    }
    /// The place to remember, if the sky's chosen screen is gone and it is started here.
    pub fn stay(&mut self) -> Option<Place> {
        self.spot.away().then(|| self.spot.choose())
    }
    /// A screen that came back while it was on counts from now.
    pub fn go_home(&mut self) {
        if self.spot.home() {
            self.spot.rest(&self.ui);
            self.carry_along();
        }
    }
    /// What hangs on the sky goes along when the sky has moved.
    fn carry_along(&self) {
        if let Some(size) = self.hanging {
            let at = place::open(self.spot.at, size, &self.spot.screens);
            let window = question::window(at, size);
            self.ui.privacy.question(Some(window));
            outputs::place(&self.ui.note, window);
            self.ui
                .note
                .update(move |s, _| s.origin = [window[0], window[1]]);
        }
        let (window, above, middle) = self.notice_window();
        outputs::place(&self.ui.notice, window);
        self.ui.notice.update(move |s, _| {
            s.above = above;
            s.middle = middle;
        });
        if self.notice_stays() {
            self.ui.notice.show()
        }
    }

    /// Whether what is open closes when the person takes hold of the sky, or else when they really
    /// drag it. A press on the words can become a switch to typing on release, and a window whose
    /// keyboard comes late has to stay up for that.
    pub fn gives_way(&self, dragging: bool) -> bool {
        self.ui.quirks.field.late().is_some() == dragging
    }
    pub fn grab(&mut self, keys: &Keys, local: [f32; 2]) -> Result<()> {
        let pointer = self.mouse(keys, local)?;
        let at = self.spot.at;
        self.spot.grab = [pointer[0] - at[0], pointer[1] - at[1]];
        Ok(())
    }
    pub fn drag(&mut self, keys: &Keys, local: [f32; 2]) -> Result<()> {
        let pointer = self.mouse(keys, local)?;
        match &self.ui.drag_image {
            Some(image) => sky::follow(image, self.spot.drag(pointer, true)),
            None => {
                self.spot.drag(pointer, false);
                self.spot.follow(&self.ui)
            }
        }
        Ok(())
    }
    /// The person let go. Gives the place to remember.
    pub fn drop(&mut self, keys: &Keys, local: [f32; 2]) -> Result<Place> {
        let pointer = self.mouse(keys, local)?;
        self.spot.drag(pointer, false);
        self.spot.rest(&self.ui);
        self.carry_along();
        if let Some(image) = &self.ui.drag_image {
            self.ui.sky.update(|s, tx| {
                s.carrying = false;
                tx.instant()
            });
            let image = image.clone();
            let nudge = self.ui.quirks.nudge.is_some();
            // Xwayland reports presentation before Mutter necessarily shows the moved window.
            // Overlap the preview for one more frame.
            self.ui.sky.after_presented(move |s, outcome, tx| {
                if s.carrying {
                    return;
                }
                if outcome.is_presented() {
                    tx.after_presented(move |s: &mut Sky, _, _| {
                        if !s.carrying {
                            sky::clear_preview(&image);
                            if nudge {
                                let _ = s.bus.send(crate::Msg::Nudge);
                            }
                        }
                    });
                } else {
                    sky::clear_preview(&image)
                }
            });
        }
        Ok(self.spot.choose())
    }
    fn mouse(&self, keys: &Keys, local: [f32; 2]) -> Result<[f32; 2]> {
        Ok(keys
            .pointer()?
            .unwrap_or_else(|| outputs::on_desktop(self.sky_window(), local)))
    }
}
