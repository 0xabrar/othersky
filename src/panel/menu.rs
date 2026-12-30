//! The short lists of choices. Each opens beside the control that was clicked, on top of
//! everything in the window, and marks what is chosen now.
use super::*;
use rune::{Align, ScrollSpec, Side};

const ROW: f32 = 34.;
const PAD: f32 = 4.;
/// More choices than this scroll.
const SEEN: usize = 6;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Menu {
    Quiet,
    Appearance,
    Speaker,
}
impl Menu {
    fn key(self) -> &'static str {
        match self {
            Menu::Quiet => "choose quiet",
            Menu::Appearance => "choose appearance",
            Menu::Speaker => "choose speaker",
        }
    }
    /// Makes this the control that opens the menu, and closes it again.
    pub(super) fn opener(self, control: El) -> El {
        control.key(self.key()).on_press(move |s: &mut Panel| {
            s.menu = if s.menu == Some(self) {
                None
            } else {
                Some(self)
            }
        })
    }
}
fn choice(p: Palette, name: &str, now: bool, pick: impl Fn(&mut Settings) + 'static) -> El {
    row()
        .key(name.to_owned())
        .h(ROW)
        .px(10.)
        .gap(10.)
        .center_y()
        .radius(8.)
        .hover(p.ctl)
        .role("menuitemradio")
        .checked(now)
        .child(
            label(name.to_owned(), 15., if now { 560. } else { 480. }, p.ink)
                .grow(1.)
                .truncate(),
        )
        .child(icon(&CHECK, 14.).color(if now { p.on } else { Color::TRANSPARENT }))
        .on_press(move |s: &mut Panel| {
            pick(&mut s.prefs);
            s.menu = None;
            s.save()
        })
}
pub(super) fn menu(s: &Panel, p: Palette, menu: Menu) -> El {
    let choices: Vec<El> = match menu {
        Menu::Quiet => [Some(1), Some(3), Some(10), None]
            .into_iter()
            .zip(QUIET)
            .map(|(minutes, name)| {
                choice(p, name, s.prefs.quiet_minutes == minutes, move |v| {
                    v.quiet_minutes = minutes
                })
            })
            .collect(),
        Menu::Appearance => [
            (Theme::System, "System"),
            (Theme::Light, "Light"),
            (Theme::Dark, "Dark"),
        ]
        .into_iter()
        .map(|(theme, name)| choice(p, name, s.prefs.theme == theme, move |v| v.theme = theme))
        .collect(),
        Menu::Speaker => {
            let others = || s.devices.speakers.iter().filter(|d| !d.id.is_empty());
            // A speaker that is gone comes back when it is plugged in. Until then it is the
            // computer's own choice that plays.
            let gone = !others().any(|d| d.id == s.prefs.speaker);
            let mut all = vec![choice(p, "System default", gone, |v| v.speaker.clear())];
            all.extend(others().map(|Device { id, name }| {
                let picked = id.clone();
                choice(p, name, s.prefs.speaker == *id, move |v| {
                    v.speaker = picked.clone()
                })
                .key(format!("speaker {id}"))
            }));
            if all.len() == 1 {
                all.push(
                    label("No other speakers found", 14., 430., p.sub)
                        .h(ROW)
                        .px(10.)
                        .align_y(Align::Center),
                )
            }
            all
        }
    };
    let width = if menu == Menu::Speaker { 300. } else { 160. };
    let height = choices.len().min(SEEN) as f32 * ROW + 2. * PAD;
    floating(motion::menu(motion::still(el())), p)
        .key("menu")
        .hit()
        .role("menu")
        .size(width, height)
        .child(
            col()
                .size(width, height)
                .padding(PAD)
                .clip_rounded(12.)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .children(choices),
        )
        .on_escape(|s: &mut Panel, _| s.menu = None)
        .anchored(menu.key(), Side::Bottom, Align::End, 6.)
}
