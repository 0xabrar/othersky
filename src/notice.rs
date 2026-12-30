//! One sentence by the sky, about something the person should know or do. One line of it is as
//! tall and as round as the pill it hangs under.
use crate::{Bus, Msg, curtain::Curtain, motion, place, sky};
use rune::{Color, Cx, El, el, row, text};

/// The most a notice takes: two lines.
pub const CARD: [f32; 2] = [440., 64.];
/// Room for its shadow.
const AROUND: f32 = 20.;

pub struct Notice {
    pub message: String,
    pub page: usize,
    /// It hangs from the top of its place, or stands on the bottom when it is above the sky.
    pub above: bool,
    /// The middle of the sky, from the left end of its place.
    pub middle: f32,
    pub shut: bool,
    pub bus: Bus,
}
impl Notice {
    pub fn new(bus: Bus) -> Self {
        Self {
            message: String::new(),
            page: 0,
            above: false,
            middle: CARD[0] / 2.,
            shut: true,
            bus,
        }
    }
    /// Its window as `[x, y, width, height]`, whether that is above the sky, and `middle`.
    pub fn window(at: [f32; 2], screens: &[place::Screen]) -> ([f32; 4], bool, f32) {
        let [x, y] = place::open(at, CARD, screens);
        let [w, h] = CARD.map(|v| v + 2. * AROUND);
        let middle = at[0] + place::SKY / 2. - x;
        ([x - AROUND, y - AROUND, w, h], y < at[1], middle)
    }
}
impl Curtain for Notice {
    fn shut(&mut self) -> &mut bool {
        &mut self.shut
    }
}
pub fn view(s: &Notice, _: &mut Cx<Notice>) -> El {
    if s.shut {
        return el();
    }
    let card = sky::surface(motion::fade(row()), place::PILL / 2.)
        .key("notice")
        .min_h(place::PILL)
        .center_y()
        .px(sky::ENDS)
        .py(9.)
        .hit()
        .child(
            text(s.message.clone())
                .font(sky::WORDS)
                .color(Color::WHITE)
                .max_w(CARD[0] - 2. * sky::ENDS)
                .wrap(),
        )
        .on_hover_change(|s: &mut Notice, h, _| {
            let _ = s.bus.send(Msg::NoticeHover(h));
        })
        .on_press(|s: &mut Notice| {
            let _ = s.bus.send(Msg::Help(s.page));
        });
    let line = sky::centred(s.middle, CARD[0] - s.middle, card)
        .w_full()
        .h_full()
        .padding(AROUND);
    if s.above {
        line.items_end()
    } else {
        line.items_start()
    }
}
