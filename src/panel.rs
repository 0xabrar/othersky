mod microphone;
use microphone::microphones;
mod home;
use home::home;
mod detail;
use detail::detail;
mod menu;
use menu::{Menu, menu};
mod account;
use account::account;
mod personal;
use personal::personal;
mod shortcut;
use shortcut::{lines, needs_line, shortcuts};
mod start;
use crate::{
    app::{Fresh, Topic},
    curtain::Curtain,
    icons::*,
    keycaps::Keycaps,
    keys::*,
    settings::*,
    *,
};
use othersky_core::{Account, Device, Devices};
use othersky_desktops::{Picker, Quirks, Sees};
use rune::{Anim, Cx, TextEdit, Tx, col, icon, row, text_input};
use start::{QUIET, start_page};
use std::cell::Cell;

const TALLEST: f32 = 550.;
/// The same field lives in the sky or in the window of the settings. See [`Field`].
pub struct Entry {
    bus: Bus,
    pub query: TextEdit,
    answering: bool,
    opened: u32,
}
impl Entry {
    pub fn new(bus: Bus) -> Self {
        Self {
            bus,
            query: field("", 4000),
            answering: false,
            opened: 0,
        }
    }
    pub fn open(&mut self, answering: bool) {
        self.answering = answering;
        self.opened = self.opened.wrapping_add(1);
    }
    pub fn view<T: 'static>(&self, get: fn(&mut T) -> &mut Entry) -> El {
        motion::typing(motion::still(el()))
            .key(format!("entry{}", self.opened))
            .w_full()
            .h_full()
            .center_y()
            .hit()
            .on_escape(move |s: &mut T, _| {
                let _ = get(s).bus.send(Msg::Close);
            })
            .child(
                text_input(&self.query, TextStyle::new(16., 480.))
                    .key("entry")
                    .mt(10.)
                    .w_full()
                    .h(30.)
                    .single_line()
                    .placeholder(
                        if self.answering {
                            "Your answer"
                        } else {
                            "Talk or type"
                        },
                        c(0xb8c2d3),
                    )
                    .color(Color::WHITE)
                    .on_edit(move |s: &mut T| &mut get(s).query)
                    .on_submit(move |s: &mut T, _| {
                        let s = get(s);
                        if !s.query.text.trim().is_empty() {
                            let _ = s.bus.send(Msg::Say(s.query.text.clone()));
                            s.query.clear()
                        }
                    }),
            )
    }
}
pub struct Panel {
    pub quirks: &'static Quirks,
    pub account: Account,
    pub devices: Devices,
    pub meter: Option<f32>,
    pub demo: bool,
    pub bus: Bus,
    pub prefs: Settings,
    pub shortcuts: Shortcuts,
    /// Whether the desktop needs a line to open othersky at login.
    pub login: State,
    /// The desktop whose config Add was clicked for, while this page is open.
    added: Option<&'static str>,
    /// What the person adds to their desktop's config themselves, instead of the page.
    lines: Vec<Line>,
    /// Those lines are to be taken out, not added.
    taking_out: bool,
    copied: bool,
    open_failed: bool,
    /// The row whose shortcut is being chosen: the one for muting, or the other.
    recording: Option<bool>,
    keycaps: [Keycaps; 2],
    entry: bool,
    /// Until when it waits for the keyboard, and what says that it is there.
    wait_keys: Option<(f64, fn() -> bool)>,
    page: usize,
    pub input: Option<Entry>,
    pub privacy: limits::Privacy,
    pub origin: [f32; 2],
    /// The screen Skydive sees right now.
    pub sees: Option<String>,
    /// How far a change is that needs a new session.
    pub fresh: Fresh,
    /// The thinking level under the pointer, until it is let go.
    level: Option<Thinking>,
    /// Where only the desktop can offer screens: there is a chosen one to change.
    pub other_screen: bool,
    /// How much of its full size the card has. Less than 1 only on a short screen.
    pub fit: f32,
    pub notes: TextEdit,
    pub start: TextEdit,
    pub stop: TextEdit,
    pub editing: bool,
    menu: Option<Menu>,
    pub tip: bool,
    hover: Option<bool>,
    opened: u32,
    pub t: f32,
    /// When the mouse in the picture set off, and at what speed. A new speed starts it again,
    /// so the person sees the one they just picked.
    trip: (f32, Option<Speed>),
    /// The meter, without its jumps.
    voice: f32,
    /// It stands on the bottom of its window, because it is above the sky.
    pub above: bool,
    shut: bool,
    /// The system asks for less motion. Only the view is told, and only `poll` needs it.
    calm: Cell<bool>,
}
impl Curtain for Panel {
    fn shut(&mut self) -> &mut bool {
        &mut self.shut
    }
}
fn field(text: &str, limit: usize) -> TextEdit {
    let mut f = TextEdit::new(text);
    f.set_max_len(Some(limit));
    f
}
impl Panel {
    pub fn new(
        bus: Bus,
        prefs: Settings,
        demo: bool,
        privacy: limits::Privacy,
        quirks: &'static Quirks,
    ) -> Self {
        Self {
            quirks,
            bus,
            demo,
            privacy,
            origin: [0.; 2],
            sees: None,
            fresh: Fresh::Off,
            level: None,
            other_screen: false,
            fit: 1.,

            account: if demo {
                Account::SignedIn("Signed in".into())
            } else {
                Account::Checking
            },
            devices: Devices::default(),
            meter: (!demo).then_some(0.),
            input: None,
            start: field(&prefs.start_phrase, 40),
            stop: field(&prefs.stop_phrase, 40),
            notes: field(&prefs.instructions, 4000),
            shortcuts: Shortcuts::default(),
            prefs,
            login: State::NotSet,
            added: None,
            lines: vec![],
            taking_out: false,
            copied: false,
            open_failed: false,
            recording: None,
            keycaps: Default::default(),
            entry: false,
            wait_keys: None,
            page: 0,
            editing: false,
            menu: None,
            tip: false,
            hover: None,
            opened: 0,
            t: 0.,
            voice: 0.,
            trip: (0., None),
            above: false,
            shut: true,
            calm: Cell::new(false),
        }
    }
    pub fn private(page: usize) -> bool {
        matches!(page, 7 | 8)
    }
    /// A part of this window in desktop pixels.
    fn on_screen(&self, [x, y, w, h]: [f32; 4]) -> [f32; 4] {
        let [left, top] = self.origin;
        let [x, y, w, h] = [x, y, w, h].map(|v| v * self.fit);
        [left + x, top + y, w, h]
    }
    /// The person's instructions count once they are done with them, not while they write.
    fn finish(&mut self) {
        if self.unfinished() {
            self.prefs.instructions = self.notes.text.clone();
            self.save()
        }
    }
    fn unfinished(&self) -> bool {
        self.notes.text != self.prefs.instructions
    }
    fn undo(&mut self) {
        self.notes = field(&self.prefs.instructions, 4000)
    }
    pub fn select(&mut self, page: usize) {
        self.finish();
        self.level = None;
        let card = self.on_screen([30., 24., 420., TALLEST]);
        self.privacy.panel(Self::private(page).then_some(card));
        self.page = page;
        self.lines.clear();
        self.open_failed = false;
        self.added = None;
    }
    pub fn open(&mut self, prefs: Settings, entry: bool, page: usize) {
        self.hover = None;
        self.start = field(&prefs.start_phrase, 40);
        self.stop = field(&prefs.stop_phrase, 40);
        self.finish();
        let instructions = std::mem::take(&mut self.prefs.instructions);
        self.prefs = Settings {
            instructions,
            ..prefs
        };
        if !entry {
            self.select(page);
            if Self::private(page) {
                self.privacy.opened();
            }
        }
        self.opened = self.opened.wrapping_add(1);
        self.entry = entry;
        self.menu = None;
        self.editing = false;
        self.tip = false;
        self.wait_keys = None;
        self.caret(entry);
        self.rest([false; 2])
    }
    /// The caret in the typing field, when this window has one.
    fn caret(&mut self, on: bool) {
        if let Some(input) = &mut self.input {
            input.query.focused = on
        }
    }
    pub fn wait_for_keys(&mut self, here: fn() -> bool, tx: &mut Tx) {
        self.caret(false);
        self.wait_keys = Some((tx.clock() + 1., here));
        tx.wake_at(tx.clock() + 0.01);
    }
    fn waits(&self) -> Option<(f64, fn() -> bool)> {
        self.wait_keys.filter(|_| !self.shut)
    }
    pub fn waiting_for_keys(&self) -> bool {
        self.waits().is_some()
    }
    fn send(&self, msg: Msg) {
        let _ = self.bus.send(msg);
    }
    fn save(&self) {
        self.send(Msg::Save(Box::new(self.prefs.clone())))
    }
}
/// Moves the live pictures. With less motion they stand still, and the microphone's bars only
/// follow the voice.
pub fn poll(s: &mut Panel, t: f64, tx: &mut Tx) -> bool {
    const STEP: f64 = 1. / 30.;
    /// A moment when every picture shows what it is about.
    const STILL: f32 = 1.3;
    if let Some((until, here)) = s.waits() {
        if here() {
            s.wait_keys = None;
            if s.entry {
                s.caret(true);
                tx.focus("entry", false);
            }
            return true;
        } else if t >= until {
            s.send(Msg::Close);
        } else {
            tx.wake_at(t + 0.01);
        }
        return false;
    }
    let voice = s.meter.unwrap_or_else(|| sky::level(t as f32));
    let listening = matches!(s.page, 0 | 2) && (voice > 0. || s.voice > 0. || s.meter.is_none());
    let spins = s.fresh == Fresh::Restarting && matches!(s.page, 3 | 6 | 7);
    let speed = (s.page == 5).then_some(s.prefs.mouse_speed);
    if s.trip.1 != speed {
        s.trip = (t as f32, speed)
    }
    if s.shut || s.entry || !listening && !spins && s.page != 5 {
        return false;
    }
    if s.calm.get() {
        let changed = s.t != STILL || s.meter.is_some() && s.voice != voice;
        s.t = STILL;
        s.trip.0 = 0.;
        s.voice = if s.meter.is_some() { voice } else { 0.4 };
        return changed;
    }
    let dt = (t as f32 - s.t).clamp(0., 0.1);
    let time = if voice > s.voice { 0.04 } else { 0.14 };
    sky::ease(&mut s.voice, voice, dt, time);
    s.t = t as f32;
    tx.wake_at(t + STEP);
    true
}
pub fn view(s: &Panel, cx: &mut Cx<Panel>) -> El {
    s.calm.set(cx.is_reduced_motion());
    if s.shut {
        s.privacy.settings(None);
    }
    if s.shut || s.waiting_for_keys() {
        if !s.entry && s.quirks.field.late().is_some() {
            // Clicks can go on to the app behind if the window comes up under the pointer with
            // nothing to click in it.
            return el()
                .w_full()
                .h_full()
                .child(el().absolute(30., 24.).size(420., TALLEST).hit());
        }
        return el();
    }
    if s.entry {
        return s
            .input
            .as_ref()
            .unwrap()
            .view(|s: &mut Panel| s.input.as_mut().unwrap());
    }
    let dark = match s.prefs.theme {
        Theme::Dark => true,
        Theme::Light => false,
        _ => cx.system_dark(),
    };
    let p = Palette::new(dark);
    let (body, height) = match s.page {
        _ if !s.lines.is_empty() => lines(s, p),
        0 => (home(s, p), TALLEST),
        1 => start_page(s, p),
        7 => (personal(s, p), 402.),
        8 => account(s, p),
        _ => detail(s, p),
    };
    let top = 24. + if s.above { TALLEST - height } else { 0. };
    // An open menu can reach beyond the card.
    let place = s.on_screen(if s.menu.is_some() {
        [0., 0., 480., 630.]
    } else {
        [30., top, 420., height]
    });
    s.privacy.settings(Some(place));
    if Panel::private(s.page) {
        s.privacy.panel(Some(place));
    }
    let mut header = row().size(380., 32.).center_y().gap(6.).absolute(20., 16.);
    if s.page != 0 {
        header = header.child(
            ib(&BACK, p, |s| {
                if !s.lines.is_empty() {
                    s.lines.clear();
                    s.open_failed = false;
                    return;
                }
                s.select(0);
                s.hover = None;
                s.editing = false;
                s.menu = None;
                s.tip = false;
                s.send(Msg::Cancel)
            })
            .ml(-6.),
        )
    }
    header = header
        .child(label(pictures::NAMES[s.page], 17., 620., p.ink).grow(1.))
        .child(ib(&X, p, |s| s.send(Msg::Close)));
    let page = if s.lines.is_empty() {
        format!("page{}", s.page)
    } else {
        "lines".into()
    };
    let mut card = motion::still(el())
        .key(format!("panel{}", s.opened))
        .transition(motion::arrive())
        .size(420., height)
        .absolute(30., top)
        // A field would keep the first Escape for itself, so the whole card listens for it.
        .on_escape(|s: &mut Panel, _| {
            if s.unfinished() {
                return s.undo();
            }
            s.send(if s.recording.is_some() {
                Msg::Cancel
            } else {
                Msg::Close
            })
        })
        // After a click something in the card can have the keys, and it would press itself.
        .on_key_preview(Panel::press)
        .hit()
        .radius(if s.page == 0 { 22. } else { 20. })
        .fill(p.bg)
        .border(1., p.ink.alpha(0.07))
        .shadow(2., 6., Color::BLACK.alpha(0.05))
        .shadow(12., 25., Color::BLACK.alpha(if dark { 0.34 } else { 0.12 }))
        .child(header.key(format!("{page} title")))
        .child(body.key(page).absolute(16., 60.));
    let mut root = el().w_full().h_full();
    if s.menu.is_some() {
        // A click anywhere else on the card only closes the menu.
        card = card.child(
            el().key("behind menu")
                .pin(Some(0.), Some(0.), Some(0.), Some(0.))
                .on_press(|s: &mut Panel| s.menu = None),
        )
    }
    root = root.child(card);
    if let Some(open) = s.menu {
        root = root.child(menu(s, p, open))
    }
    root
}
#[derive(Clone, Copy)]
pub struct Palette {
    pub card: Color,
    pub ink: Color,
    pub sub: Color,
    pub line: Color,
    pub bg: Color,
    pub ctl: Color,
    pub on: Color,
    /// Words about something that went wrong, or that worked.
    pub bad: Color,
    pub good: Color,
    pub dark: bool,
}
impl Palette {
    fn new(dark: bool) -> Self {
        let [bg, card, ink, sub, line, ctl, on, bad, good] = if dark {
            [
                0x17191e, 0x1e2127, 0xeceef2, 0xa3a9b5, 0x2b2f37, 0x282c34, 0x3f83e6, 0xff8f85,
                0x7fd1a0,
            ]
        } else {
            [
                0xfbfbfc, 0xffffff, 0x1b1d22, 0x5b606b, 0xe7e9ed, 0xf3f4f6, 0x2f74d8, 0xb3261e,
                0x1c6b3c,
            ]
        }
        .map(c);
        Self {
            bg,
            card,
            ink,
            sub,
            line,
            ctl,
            on,
            bad,
            good,
            dark,
        }
    }
    pub fn tint(self, i: usize) -> (Color, Color) {
        let (b, f) = if self.dark {
            (
                [0x232a42, 0x1b2f45, 0x1a2a49, 0x362b18, 0x3a2231, 0x24223f],
                [0xa9b9f5, 0x8cc4fb, 0x8fb8ff, 0xeabf6f, 0xf1a3c6, 0xb4acf5],
            )
        } else {
            (
                [0xe8ecfb, 0xe2f0ff, 0xdce9fd, 0xfdf0d7, 0xfbe5ea, 0xe7e5f8],
                [0x4059ae, 0x1b67ba, 0x1b52b0, 0x8a590b, 0xa1396f, 0x463c9b],
            )
        };
        (c(b[i]), c(f[i]))
    }
}
fn ib(i: &'static rune::Icon, p: Palette, f: fn(&mut Panel)) -> El {
    motion::give(el(), 0.96)
        .key(i.name)
        .size(32., 32.)
        .radius(8.)
        .center()
        .hover(p.ctl)
        .child(icon(i, 18.).color(p.sub))
        .on_press(f)
}
fn group(p: Palette) -> El {
    col()
        .w(388.)
        .radius(12.)
        .fill(p.card)
        .border(1., p.line)
        .shadow(1., 2., Color::BLACK.alpha(0.05))
}
fn divider(p: Palette) -> El {
    el().w(388.).h(1.).fill(p.line)
}
fn line(p: Palette, name: &str, sub: &str, i: Option<&'static rune::Icon>) -> El {
    let mut row = row()
        .size(388., if sub.is_empty() { 52. } else { 60. })
        .center_y()
        .gap(12.)
        .px(14.);
    if let Some(icon_data) = i {
        row = row.child(icon(icon_data, 20.).color(p.sub))
    }
    let mut words = col()
        .gap(2.)
        .grow(1.)
        .child(label(name.to_owned(), 15., 520., p.ink));
    if !sub.is_empty() {
        words = words.child(label(sub.to_owned(), 14., 430., p.sub))
    }
    row.child(words)
}
fn toggle(
    p: Palette,
    name: &str,
    sub: &str,
    i: Option<&'static rune::Icon>,
    s: &Settings,
    get: fn(&mut Settings) -> &mut bool,
) -> El {
    let on = *get(&mut s.clone());
    line(p, name, sub, i)
        .key(name)
        .role("switch")
        .checked(on)
        .on_press(move |s: &mut Panel| {
            let val = get(&mut s.prefs);
            *val = !*val;
            s.save()
        })
        .child(
            el().key("track")
                .size(34., 20.)
                .radius(10.)
                .fill(if on { p.on } else { c(0x8f96a3) })
                .motion(motion::COLOUR)
                .child(
                    el().key("thumb")
                        .animated_changes()
                        .frame_motion(Anim::INSTANT)
                        .absolute(2., 2.)
                        .offset(if on { 14. } else { 0. }, 0.)
                        .offset_motion(motion::KNOB)
                        .size(16., 16.)
                        .radius(8.)
                        .fill(Color::WHITE)
                        .shadow(1., 2., Color::BLACK.alpha(0.2)),
                ),
        )
}
/// What floats over the settings: a menu, or a word of explanation.
fn floating(el: El, p: Palette) -> El {
    el.radius(12.).fill(p.card).border(1., p.line).shadow(
        8.,
        22.,
        Color::BLACK.alpha(if p.dark { 0.4 } else { 0.16 }),
    )
}
/// A button that opens a menu and shows what is chosen now.
fn opener(p: Palette, menu: Menu, now: &str) -> El {
    menu.opener(face(p, now).gap(8.).child(icon(&DOWN, 14.).color(p.sub)))
}
fn face(p: Palette, name: &str) -> El {
    motion::give(row(), 0.98)
        .px(13.)
        .h(34.)
        .radius(8.)
        .center()
        .border(1., p.line)
        .hover(p.ctl)
        .child(label(name.to_string(), 15., 550., p.ink))
}
fn button(p: Palette, name: &str, press: fn(&mut Panel)) -> El {
    face(p, name).on_press(press)
}
fn hint(p: Palette, name: &str) -> El {
    label(name.to_string(), 14., 400., p.sub).ml(4.)
}
/// What a change on this page does to the conversation, and how far it is.
fn news(s: &Panel, p: Palette, topic: Topic) -> El {
    let (image, colour, words) = match s.fresh {
        Fresh::Restarting => (&SPINNER, p.tint(5).1, "Restarting Skydive…"),
        Fresh::Has(which) if which == topic => (
            &CHECK,
            p.good,
            match topic {
                Topic::Screen => "Skydive sees this screen now.",
                Topic::Instructions => "Your instructions are in use.",
                Topic::Thinking => match s.prefs.thinking {
                    Thinking::None => "Thinking is off.",
                    Thinking::Low => "Thinking is set to Low.",
                    Thinking::Medium => "Thinking is set to Medium.",
                    Thinking::High => "Thinking is set to High.",
                },
            },
        ),
        Fresh::Off => (
            &INFO,
            p.sub,
            "Skydive is off. Changes count from the next start.",
        ),
        Fresh::On | Fresh::Has(_) => (
            &INFO,
            p.sub,
            match topic {
                Topic::Screen => "Another screen starts a new conversation.",
                Topic::Thinking => "Changing this starts a new conversation.",
                Topic::Instructions => "Saving starts a new conversation.",
            },
        ),
    };
    let turn = if s.fresh == Fresh::Restarting {
        s.t * 7.
    } else {
        0.
    };
    motion::fade(row())
        .key(words)
        .mt(12.)
        .ml(4.)
        .h(18.)
        .gap(8.)
        .center_y()
        .child(icon(image, 16.).color(colour).rotate(turn))
        .child(label(words, 14., 430., colour))
}
fn segments(p: Palette, names: [&str; 3], now: usize, change: fn(&mut Settings, usize)) -> El {
    let mut r = row().size(388., 42.).padding(3.).radius(11.).fill(p.ctl);
    for (i, name) in names.iter().enumerate() {
        let mut b = el()
            .size(382. / 3., 36.)
            .center()
            .radius(8.)
            .on_press(move |s: &mut Panel| {
                change(&mut s.prefs, i);
                s.save()
            });
        if i == now {
            b = b
                .fill(if p.dark { c(0x3a404b) } else { p.card })
                .border(1., p.ink.alpha(0.06))
                .shadow(1., 3., Color::BLACK.alpha(0.09))
        }
        r = r.child(b.child(label(
            name.to_string(),
            15.,
            530.,
            if i == now { p.ink } else { p.sub },
        )))
    }
    r
}
fn selected<'a>(list: &'a [Device], id: &str) -> &'a str {
    list.iter()
        .find(|d| d.id == id)
        .map_or("System default", |d| d.name.as_str())
}
fn picker(p: Palette, title: &str, value: &str) -> El {
    line(p, title, "", None).child(
        Menu::Speaker
            .opener(el())
            .w(215.)
            .h(34.)
            .px(10.)
            .radius(8.)
            .center_y()
            .hover(p.ctl)
            .child(
                row()
                    .center_y()
                    .child(label(value.to_owned(), 15., 470., p.ink).w(172.).truncate())
                    .child(icon(&DOWN, 14.).color(p.sub)),
            ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use othersky_core::Limits;

    #[test]
    fn private_pages_stay_guarded_until_back_or_close() {
        let hands = limits::Privacy::default();
        let (bus, _) = std::sync::mpsc::channel();
        let mut panel = Panel::new(
            bus,
            Settings::default(),
            true,
            hands.clone(),
            Quirks::of(Desktop::X11),
        );
        for page in 0..pictures::NAMES.len() {
            panel.select(page);
            assert_eq!(hands.private_keys(), page == 7 || page == 8);
            assert_eq!(hands.private_at([40, 40]), hands.private_keys());
        }
        panel.select(0);
        assert!(!hands.private_keys());

        // Both requests can arrive before Rune has drawn either page.
        hands.opening([30., 24., 420., 550.]);
        hands.opening([630., 24., 420., 550.]);
        assert!(hands.private_keys() && hands.private_at([40, 40]));
        panel.open(Settings::default(), false, 7);
        assert!(hands.private_at([40, 40]) && hands.private_at([640, 40]));
        panel.select(0);
        assert!(hands.private_keys() && hands.private_at([640, 40]));
        panel.origin = [600., 0.];
        panel.open(Settings::default(), false, 8);
        assert!(!hands.private_at([40, 40]) && hands.private_at([640, 40]));
        panel.select(7);
        assert!(hands.private_keys() && hands.private_at([640, 40]));
        panel.select(3);
        assert!(!hands.private_keys());
        panel.select(7);
        panel.select(0);
        assert!(!hands.private_keys() && !hands.private_at([640, 40]));
    }

    #[test]
    fn instructions_count_once_the_person_is_done_with_them() {
        let (bus, sent) = std::sync::mpsc::channel();
        let prefs = Settings::default();
        let mut panel = Panel::new(
            bus,
            prefs.clone(),
            false,
            limits::Privacy::default(),
            Quirks::of(othersky_core::Desktop::X11),
        );
        let mut saved = || match sent.try_recv() {
            Ok(Msg::Save(prefs)) => Some(prefs.instructions),
            Ok(_) => panic!("something else"),
            Err(_) => None,
        };
        panel.open(prefs, false, 7);
        assert_eq!(saved(), None);
        panel.notes = field("Kee", 4000);
        // Another change doesn't take the draft along.
        panel.save();
        assert_eq!(saved().as_deref(), Some(""));
        panel.undo();
        assert!(!panel.unfinished());
        let ways: [fn(&mut Panel); 2] = [Panel::finish, |p| p.select(0)];
        for done in ways {
            panel.notes = field("Keep it short.", 4000);
            done(&mut panel);
            assert_eq!(saved().as_deref(), Some("Keep it short."));
            done(&mut panel);
            assert_eq!(saved(), None);
            panel.notes = field("", 4000);
            panel.finish();
            assert_eq!(saved().as_deref(), Some(""));
            panel.select(7);
        }
        // Opened again from somewhere else, with settings that don't know the draft yet.
        panel.notes = field("In English.", 4000);
        panel.open(Settings::default(), false, 6);
        assert_eq!(saved().as_deref(), Some("In English."));
        assert_eq!(panel.prefs.instructions, "In English.");
    }
}
