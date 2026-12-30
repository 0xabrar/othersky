use super::*;
pub(super) fn personal(s: &Panel, p: Palette) -> El {
    let notes = text_input(&s.notes, TextStyle::new(15., 400.).lh(21.75))
        .key("notes")
        .size(360., 108.)
        .color(p.ink)
        .placeholder("Keep answers short.", p.sub)
        .on_edit(|s: &mut Panel| &mut s.notes);
    let mut choices = row().w(360.).h(34.).mt(8.).gap(8.).justify_end();
    if s.unfinished() {
        choices = choices
            .child(button(p, "Cancel", Panel::undo))
            .child(button(p, "Done", Panel::finish).fill(p.ctl))
    }
    col()
        .w(388.)
        .child(hint(p, "Your instructions"))
        .child(
            group(p)
                .mt(10.)
                .h(175.)
                .padding(13.)
                .child(notes)
                .child(choices),
        )
        .child(hint(p, "Choose Done or leave this page to save.").mt(10.))
        .child(news(s, p, Topic::Instructions))
        .child(
            group(p)
                .mt(14.)
                .child(line(p, "Appearance", "", None).child(opener(
                    p,
                    Menu::Appearance,
                    match s.prefs.theme {
                        Theme::System => "System",
                        Theme::Light => "Light",
                        Theme::Dark => "Dark",
                    },
                ))),
        )
}
