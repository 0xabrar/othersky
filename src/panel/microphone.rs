use super::*;
use rune::{Icon, ScrollSpec};

const LAPTOP: Icon = Icon {
    name: "laptop",
    view: 24.,
    body: r#"<path d="M4 17V6a1 1 0 0 1 1-1h14a1 1 0 0 1 1 1v11" fill="currentColor" opacity=".2"/><path d="M4 17V6a1 1 0 0 1 1-1h14a1 1 0 0 1 1 1v11M2 17h20v2H2zM11 8h2" stroke="currentColor" stroke-width="1.5" fill="none" stroke-linecap="round"/>"#,
};
const HEADSET: Icon = Icon {
    name: "headphones",
    view: 24.,
    body: r#"<path d="M3 16v-4a9 9 0 1 1 18 0v4M3 15a2 2 0 0 1 2-2h3v7H5a2 2 0 0 1-2-2zM21 15a2 2 0 0 0-2-2h-3v7h3a2 2 0 0 0 2-2z" stroke="currentColor" stroke-width="1.5" fill="none" stroke-linejoin="round"/>"#,
};
pub(super) fn microphones(s: &Panel, p: Palette) -> (El, f32) {
    let devices = &s.devices.microphones;
    let current = &s.prefs.microphone;
    let missing = !current.is_empty() && !devices.iter().any(|d| d.id == *current);
    if !devices.iter().any(|d| !d.id.is_empty()) {
        return (
            group(p).child(line(
                p,
                "No microphone found",
                "Plug one in or type instead.",
                Some(&MICROPHONE),
            )),
            60.,
        );
    }
    let mut rows = col().w(388.);
    let mut height = 0.0f32;
    let default = Device {
        id: String::new(),
        name: "System default".into(),
    };
    for d in std::iter::once(&default).chain(devices.iter().filter(|d| !d.id.is_empty())) {
        let id = d.id.clone();
        let selected = if id.is_empty() {
            current.is_empty() || missing
        } else {
            current == &id
        };
        let name = d.name.to_lowercase();
        let symbol = if name.contains("headphone") || name.contains("headset") {
            &HEADSET
        } else if name.contains("digital") || name.contains("built-in") {
            &LAPTOP
        } else {
            &MICROPHONE
        };
        let mark = el().size(18., 18.).radius(9.).center();
        let mut words = col()
            .grow(1.)
            .gap(2.)
            .child(label(d.name.clone(), 15., 520., p.ink).w(294.).truncate());
        let h = if id.is_empty() {
            words = words.child(label("Follows your computer’s setting", 14., 430., p.sub));
            60.
        } else {
            rows = rows.child(divider(p));
            52.
        };
        height += h;
        rows = rows.child(
            row()
                .key(format!("mic-{}", id))
                .size(388., h)
                .px(14.)
                .gap(12.)
                .center_y()
                .hover(p.ctl)
                .role("radio")
                .checked(selected)
                .child(icon(symbol, 20.).color(p.sub))
                .child(words)
                .child(if selected {
                    mark.fill(p.on).child(icon(&CHECK, 12.).color(Color::WHITE))
                } else {
                    mark.border(1.5, c(0xb9bfc9))
                })
                .on_press(move |s: &mut Panel| {
                    s.prefs.microphone = id.clone();
                    s.save()
                }),
        );
    }
    if missing {
        rows = rows.child(divider(p)).child(line(
            p,
            "Saved microphone unplugged",
            "It comes back when you plug it in",
            Some(&HEADSET),
        ));
        height += 61.;
    }
    let height = height.min(270.);
    (
        group(p)
            .h(height)
            .clip_rounded(12.)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .child(rows),
        height,
    )
}
