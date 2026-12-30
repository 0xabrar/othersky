use crate::place::{self, Screen};
use crate::{Bus, Msg, answers_windows::Page, c, icons::X, motion};
use othersky_core::{Draw, Layout, Rgba};
use othersky_desktops::Sees;
use othersky_ink::{Bounds, Canvas, Note, Run, place};
use rune::{Color, Cx, El, Family, InlineBox, Pixels, TextStyle, Transition, el, icon, text};
use std::collections::HashSet;

struct Raster {
    at: [f32; 2],
    size: [f32; 2],
    pixels: Pixels,
    mask: std::sync::OnceLock<Vec<x11rb::protocol::xproto::Rectangle>>,
}
impl Raster {
    pub fn new(at: [f32; 2], w: u32, h: u32, pixels: Vec<u8>) -> Self {
        Self {
            at,
            size: [w as f32, h as f32],
            mask: Default::default(),
            pixels: Pixels::from_rgba(w, h, pixels),
        }
    }
}
pub fn desktop(w: u32, h: u32) -> Layout {
    Layout {
        epoch: 0,
        size: [w, h],
        screen: othersky_core::Screen {
            id: String::new(),
            name: String::new(),
            desktop: [0, 0, w as i32, h as i32],
        },
    }
}

/// The dismiss button sits on a note's corner, so it hangs over by this much.
const CROSS: f32 = 24.;
const OVER: f32 = 9.;

pub struct Sheet {
    bus: Bus,
    layout: Layout,
    canvas: Canvas,
    drawing: Option<Raster>,
    cards: Vec<Card>,
    hidden: HashSet<u64>,
    close: Option<u64>,
    plan: Option<String>,
    sky: [f32; 2],
    screens: Vec<Screen>,
    size: f32,
}
impl Sheet {
    pub fn new(bus: Bus, layout: Layout, size: u8) -> Self {
        Self {
            bus,
            canvas: Canvas::new(layout.clone()),
            sky: [0.; 2],
            screens: vec![Screen {
                id: String::new(),
                area: [0., 0., layout.size[0] as f32, layout.size[1] as f32],
            }],
            layout,
            drawing: None,
            cards: vec![],
            hidden: HashSet::new(),
            close: None,
            plan: None,
            size: size.into(),
        }
    }
    pub fn layout(&mut self, layout: Layout) {
        if layout == self.layout {
            return;
        }
        self.canvas = Canvas::new(layout.clone());
        self.layout = layout;
        self.drawing = None;
        self.hidden.clear();
        self.arrange();
    }
    pub fn anchor(&mut self, sky: [f32; 2], screens: Vec<Screen>) {
        self.sky = sky;
        self.screens = screens;
        self.arrange()
    }
    pub fn begin_request(&mut self) {
        self.canvas.begin_request()
    }
    pub fn resize(&mut self, size: u8) {
        self.size = size.into();
        self.arrange()
    }
    pub fn plan(&mut self, question: Option<String>) {
        self.plan = question;
        self.arrange()
    }
    pub fn draw(&mut self, draw: &Draw) {
        let Ok(changes) = self.canvas.draw(draw) else {
            return;
        };
        if matches!(draw, Draw::Clear) {
            self.drawing = None;
            self.close = None;
            self.hidden.clear();
        } else if changes.damage.is_some()
            && let Some(r) = self.canvas.pixels()
        {
            let [x, y, ..] = self.layout.screen.desktop.map(|v| v as f32);
            self.drawing = Some(Raster::new([x, y], r.width, r.height, r.pixels.to_vec()));
        }
        if changes.notes {
            let notes = self.canvas.text();
            // The canvas puts what was drawn just now last. A note that was put away comes back
            // when Skydive draws it again, since the person asked for it again.
            if matches!(draw, Draw::Text { .. } | Draw::Shape { .. })
                && let Some(drawn) = notes.last()
            {
                self.hidden.remove(&drawn.id);
            }
            self.hidden.retain(|id| notes.iter().any(|n| n.id == *id));
            let count = notes
                .iter()
                .filter(|n| {
                    !self.hidden.contains(&n.id) && !self.cards.iter().any(|c| c.id == n.id)
                })
                .count();
            if count > 0 {
                let _ = self.bus.send(Msg::Arrived(count as u64));
            }
            self.arrange()
        }
    }
    fn arrange(&mut self) {
        let mut cards = vec![];
        let mut avoid = vec![];
        let [cx, cy] = self.sky.map(|v| v + place::SKY / 2.);
        let screen = self
            .screens
            .iter()
            .map(|s| s.area)
            .find(|[x, y, w, h]| cx >= *x && cx < x + w && cy >= *y && cy < y + h)
            .unwrap_or([
                0.,
                0.,
                self.layout.size[0] as f32,
                self.layout.size[1] as f32,
            ]);
        if let Some(question) = &self.plan {
            let mut card = Card::measure(
                0,
                &[Run::Text(question.clone())],
                self.size,
                screen,
                [1.; 4],
                c(0x0a0b0f),
            );
            self.by_sky(&mut card, &avoid, screen);
            avoid.push(card.bounds);
            cards.push(card);
        }
        for n in self
            .canvas
            .text()
            .iter()
            .filter(|n| !self.hidden.contains(&n.id))
        {
            let card = if n.placed {
                let shared = self.layout.screen.desktop.map(|v| v as f32);
                Card::new(n, self.size, shared, &avoid)
            } else {
                let mut card = Card::measure(
                    n.id,
                    &n.runs,
                    n.size.unwrap_or(self.size),
                    screen,
                    n.foreground(),
                    rgba(n.backing),
                );
                self.by_sky(&mut card, &avoid, screen);
                card
            };
            avoid.push(card.bounds);
            cards.push(card)
        }
        for c in &cards {
            self.canvas.measured(c.id, c.bounds)
        }
        self.cards = cards;
        self.close = None;
    }
    fn by_sky(&self, card: &mut Card, avoid: &[Bounds], screen: Bounds) {
        let [_, _, w, h] = card.bounds;
        let [x, mut y] = place::open(self.sky, [w, h], &self.screens);
        let up = y < self.sky[1];
        for &[a, b, width, height] in avoid {
            if x + w > a && x < a + width && y + h > b && y < b + height {
                y = if up {
                    b - h - place::GAP
                } else {
                    b + height + place::GAP
                };
            }
        }
        card.bounds = [
            x.round(),
            y.clamp(screen[1], (screen[1] + screen[3] - h).max(screen[1]))
                .round(),
            w,
            h,
        ];
    }
    pub fn mask(&self) -> Vec<x11rb::protocol::xproto::Rectangle> {
        let scale = crate::outputs::unit();
        let mut mask = Vec::new();
        if let Some(r) = &self.drawing
            && let Some(img) = self.canvas.pixels()
        {
            mask.extend_from_slice(
                r.mask
                    .get_or_init(|| crate::clip::pixels(r.at, img.width, img.pixels, scale)),
            );
        }
        for card in &self.cards {
            crate::clip::rounded(&mut mask, card.bounds.map(|v| v * scale), 24. * scale);
            if self.close == Some(card.id) {
                let [x, y, w, _] = card.bounds;
                crate::clip::rounded(
                    &mut mask,
                    [x + w - CROSS + OVER, y - OVER, CROSS, CROSS].map(|v| v * scale),
                    CROSS * scale / 2.,
                );
            }
        }
        mask
    }
    pub fn hover(&mut self, [x, y]: [f32; 2]) {
        let on = |c: &Card, over: f32| {
            let [a, b, w, h] = c.bounds;
            x >= a && x < a + w + over && y >= b - over && y < b + h
        };
        // The way to the button leads past the edge of the note it belongs to.
        let kept = self
            .cards
            .iter()
            .find(|c| self.close == Some(c.id) && on(c, OVER));
        self.close = kept
            .or_else(|| self.cards.iter().rev().find(|c| c.id != 0 && on(c, 0.)))
            .map(|c| c.id);
    }
}
fn rgba([r, g, b, a]: Rgba) -> Color {
    let [r, g, b] = [r, g, b].map(rune::color::srgb_decode);
    Color { r, g, b, a }
}
/// The type of the answers. A question uses it too.
pub fn style(size: f32) -> TextStyle {
    TextStyle::new(size, 500.)
        .family(Family::Named("Inter"))
        .lh((size * 1.4).round().max(1.))
        .tracking(size * 0.0125)
}
struct Card {
    id: u64,
    bounds: Bounds,
    text: String,
    slots: Vec<(usize, InlineBox)>,
    formulas: Vec<Pixels>,
    style: TextStyle,
    ink: Color,
    paper: Color,
}
impl Card {
    fn new(note: &Note, size: f32, screen: Bounds, avoid: &[Bounds]) -> Self {
        let mut card = Self::measure(
            note.id,
            &note.runs,
            note.size.unwrap_or(size),
            screen,
            note.foreground(),
            rgba(note.backing),
        );
        let [_, _, w, h] = card.bounds;
        card.bounds = place(note, [w, h], screen, avoid).map(f32::round);
        card
    }
    fn measure(
        id: u64,
        runs: &[Run],
        mut size: f32,
        screen: Bounds,
        colour: Rgba,
        paper: Color,
    ) -> Self {
        let [_, _, w, h] = screen;
        size = size.min(h.max(1.));
        let mut wide = false;
        loop {
            let style = style(size);
            let mut content = String::new();
            let mut slots = vec![];
            let mut formulas = vec![];
            for run in runs {
                match run {
                    Run::Text(t) => content.push_str(t),
                    Run::Math(f) => {
                        if f.display && !content.is_empty() {
                            content.push('\n')
                        }
                        if let Some(pic) = f.render(size, colour) {
                            let scale = ((w - 38.).max(1.) / pic.width as f32).min(1.);
                            let slot =
                                InlineBox::new(pic.width as f32 * scale, pic.height as f32 * scale)
                                    .baseline(pic.baseline * scale);
                            slots.push((content.len(), slot));
                            formulas.push(Pixels::from_rgba(pic.width, pic.height, pic.pixels));
                        } else {
                            content.push_str(&f.source)
                        }
                        if f.display {
                            content.push('\n')
                        }
                    }
                }
            }
            let limit = (size * if wide { 30. } else { 18. }).min((w - 38.).max(1.));
            let (tw, th) = rune::text::measure_inline_with(
                &content,
                &[],
                &slots,
                style,
                Some(limit),
                rune::text::RichLayoutOptions::new().wrap_anywhere(),
            );
            if !wide && th > style.line_height * 6. + 0.5 {
                wide = true;
                continue;
            }
            if th + 22. > h && size > 1. {
                size = (size * 0.9).max(1.);
                continue;
            }
            return Self {
                id,
                bounds: [0., 0., tw.ceil() + 38., th.ceil() + 22.],
                text: content,
                slots,
                formulas,
                style,
                ink: rgba(colour),
                paper,
            };
        }
    }
    fn view(&self, close: bool, origin: [f32; 2], sees: Sees) -> El {
        let [x, y, w, h] = self.bounds;
        let mut body = text(self.text.clone())
            .font(self.style)
            .color(self.ink)
            .w((w - 38.).max(1.))
            .wrap_anywhere();
        for ((at, slot), pixels) in self.slots.iter().zip(&self.formulas) {
            body = body.inline(*at, *slot, el().pixels(pixels))
        }
        let id = self.id;
        // The card's key stays the same through text, colour, size and position updates, so only
        // a new note arrives, and one that is drawn again changes where it is.
        let mut card = motion::answer(motion::still(el()))
            .key(format!("note-{id}"))
            .absolute(x - origin[0], y - origin[1])
            .size(w, h)
            .px(19.)
            .py(11.)
            .radius(24.)
            .fill(self.paper)
            .border(1., Color::WHITE.alpha(0.18))
            .shadow(6., 18., Color::BLACK.alpha(0.26))
            .child(body);
        // Where we see the whole mouse, the controller looks for the note under it.
        if sees == Sees::OurWindows && id != 0 {
            card = card.hit().on_hover_change(move |page: &mut Page, on, tx| {
                let mut s = page.sheet.lock().expect("ink");
                if on {
                    s.close = Some(id)
                } else if s.close == Some(id) {
                    s.close = None
                }
                tx.animated()
            });
        }
        if close {
            card = card.child(
                motion::fade(motion::give(el(), 0.9))
                    .key("dismiss")
                    .animated_changes()
                    .absolute(w - CROSS + OVER, -OVER)
                    .size(CROSS, CROSS)
                    .radius(CROSS / 2.)
                    .center()
                    .fill(c(0x343842))
                    .hit()
                    .label("Dismiss note")
                    .child(icon(&X, 14.).color(Color::WHITE))
                    .on_press(move |page: &mut Page| {
                        let mut s = page.sheet.lock().expect("ink");
                        s.hidden.insert(id);
                        s.cards.retain(|c| c.id != id);
                        s.close = None;
                    }),
            );
        }
        card
    }
}
pub fn view(page: &Page, _: &mut Cx<Page>) -> El {
    let mut root = el().w_full().h_full();
    if page.shut {
        return root;
    }
    let s = page.sheet.lock().expect("ink");
    if let Some(r) = &s.drawing {
        root = root.child(
            motion::still(el())
                .key("drawing")
                .transition(Transition::none())
                .absolute(r.at[0] - page.origin[0], r.at[1] - page.origin[1])
                .size(r.size[0], r.size[1])
                .pixels(&r.pixels),
        )
    }
    for card in &s.cards {
        root = root.child(card.view(s.close == Some(card.id), page.origin, page.sees))
    }
    root
}

#[cfg(test)]
mod tests {
    use super::*;
    use othersky_core::Axis::At;
    use std::sync::mpsc;
    #[test]
    fn a_restyled_note_arrives_once_and_can_be_erased_at_its_measured_edge() {
        let (bus, rx) = mpsc::channel();
        let mut sheet = Sheet::new(bus, desktop(1152, 720), 20);
        let note = |size| Draw::Text {
            text: "Some text".into(),
            at: Some([At(130.), At(120.)]),
            size,
            colour: None,
            label: false,
        };
        sheet.draw(&note(None));
        let id = sheet.cards[0].id;
        assert!(matches!(rx.try_recv(), Ok(Msg::Arrived(1))));
        sheet.begin_request();
        sheet.draw(&note(Some(34.)));
        assert_eq!(sheet.cards.len(), 1);
        assert_eq!(sheet.cards[0].id, id);
        assert!(rx.try_recv().is_err());
        let [x, y, w, h] = sheet.cards[0].bounds;
        let near = [x + w - 4., y + h / 2.];
        sheet.hover(near);
        assert_eq!(sheet.close, Some(id));
        let on_the_button = [x + w + 5., y - 5.];
        sheet.hover(on_the_button);
        assert_eq!(sheet.close, Some(id), "it stays under the pointer");
        sheet.hover([x + w + 40., y]);
        assert_eq!(sheet.close, None);
        sheet.hover(on_the_button);
        assert_eq!(sheet.close, None, "only the note brings it");
        sheet.draw(&Draw::Erase {
            points: vec![near.map(At)],
            size: Some(8.),
        });
        assert!(sheet.cards.is_empty());
        assert!(sheet.close.is_none());
    }
    #[test]
    fn a_note_that_was_put_away_comes_back_when_it_is_drawn_again() {
        let (bus, rx) = mpsc::channel();
        let mut sheet = Sheet::new(bus, desktop(1152, 720), 20);
        let note = |text: &str, y| Draw::Text {
            text: text.into(),
            at: Some([At(130.), At(y)]),
            size: None,
            colour: None,
            label: true,
        };
        sheet.draw(&note("One", 120.));
        sheet.draw(&note("Two", 400.));
        sheet.hidden.insert(sheet.cards[0].id);
        sheet.arrange();
        assert_eq!(sheet.cards.len(), 1);
        while rx.try_recv().is_ok() {}
        sheet.draw(&note("Two", 400.));
        assert_eq!(sheet.cards.len(), 1, "another note leaves it away");
        assert!(rx.try_recv().is_err());
        sheet.draw(&note("One", 120.));
        assert_eq!(sheet.cards.len(), 2);
        assert!(matches!(rx.try_recv(), Ok(Msg::Arrived(1))));
    }
    #[test]
    fn unplaced_replies_follow_the_sky_even_on_an_unshared_display() {
        let (bus, _) = mpsc::channel();
        let mut sheet = Sheet::new(bus, desktop(800, 720), 20);
        let screens = vec![Screen {
            id: "other".into(),
            area: [800., 0., 1024., 720.],
        }];
        sheet.anchor([1200., 10.], screens.clone());
        sheet.draw(&Draw::Text {
            text: "Answer".into(),
            at: None,
            size: None,
            colour: None,
            label: false,
        });
        let [x, y, w, _] = sheet.cards[0].bounds;
        assert!((x + w / 2. - 1222.).abs() <= 0.5);
        assert_eq!(y, 108.);
        sheet.anchor([1200., 660.], screens);
        let [_, y, _, h] = sheet.cards[0].bounds;
        assert!(y + h <= 606.);
    }
    #[test]
    fn wraps_long_text_and_renders_inline_math() {
        let (bus, _) = mpsc::channel();
        let mut sheet = Sheet::new(bus, desktop(850, 310), 24);
        sheet.draw(&Draw::Text {
            text: "The area is $x^2$. ".repeat(25),
            at: Some([At(90.), At(70.)]),
            size: None,
            colour: None,
            label: false,
        });
        let c = &sheet.cards[0];
        assert!(!c.formulas.is_empty());
        assert!(c.bounds[2] <= 850. && c.bounds[3] <= 310.);
        assert_eq!(c.text.matches("The area is").count(), 25);
    }
}
