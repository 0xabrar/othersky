use super::*;
pub(super) fn home(s: &Panel, p: Palette) -> El {
    let mut root = el().size(388., 474.);
    for i in 0..8 {
        let item = if i < 6 {
            let mut prefs;
            let settings = if i == 0 {
                prefs = s.prefs.clone();
                prefs.toggle_shortcut = s.shortcuts.works(0).into();
                &prefs
            } else {
                &s.prefs
            };
            pictures::tile(
                i,
                settings,
                s.t,
                s.voice,
                selected(&s.devices.microphones, &s.prefs.microphone),
            )
        } else {
            row()
                .px(13.)
                .center_y()
                .gap(8.)
                .size(189., 42.)
                .radius(12.)
                .fill(p.card)
                .hover(p.ctl)
                .border(1., p.line)
                .child(
                    icon(
                        if i == 6 {
                            &SLIDERS_HORIZONTAL
                        } else {
                            &USER_CIRCLE
                        },
                        18.,
                    )
                    .color(p.sub),
                )
                .child(label(pictures::NAMES[i + 1], 15., 530., p.ink))
        };
        root = root.child(
            motion::give(item, 0.98)
                .key(pictures::NAMES[i + 1])
                .absolute((i % 2) as f32 * 199., (i / 2) as f32 * 144.)
                .on_press(move |s: &mut Panel, tx: &mut Tx| {
                    s.select(i + 1);
                    if s.page == 8 {
                        s.send(Msg::Refresh);
                    }
                    tx.instant()
                }),
        );
    }
    root
}
