use super::*;
pub(super) const QUIET: [&str; 4] = ["1 minute", "3 minutes", "10 minutes", "Never"];
pub(super) fn start_page(s: &Panel, p: Palette) -> (El, f32) {
    let prefs = &s.prefs;
    let (first, mut h) = shortcuts(s, p);
    let mut root = col().w(388.).child(first);
    let mut options = group(p).mt(14.).child(toggle(
        p,
        "Start and stop by voice",
        if prefs.voice_start {
            "Heard only on this computer until it starts"
        } else {
            "Say “start othersky”"
        },
        Some(&WAVEFORM),
        prefs,
        |s| &mut s.voice_start,
    ));
    h += 298.;
    if prefs.voice_start {
        if s.editing {
            for starting in [true, false] {
                let field = text_input(
                    if starting { &s.start } else { &s.stop },
                    TextStyle::new(15., 420.),
                )
                .key(if starting { "start" } else { "stop" })
                .single_line()
                .size(170., 24.)
                .color(p.ink)
                .on_edit(move |s: &mut Panel| if starting { &mut s.start } else { &mut s.stop })
                .on_input_change(|s: &mut Panel, _| {
                    if s.valid_phrases() {
                        s.prefs.start_phrase = s.start.text.clone();
                        s.prefs.stop_phrase = s.stop.text.clone();
                        s.save()
                    }
                })
                .on_submit(|s: &mut Panel, _| s.send(Msg::Phrased));
                options = options.child(divider(p)).child(
                    line(
                        p,
                        if starting {
                            "To start, say"
                        } else {
                            "To stop, say"
                        },
                        "",
                        None,
                    )
                    .child(
                        el().size(190., 34.)
                            .radius(8.)
                            .border(1., p.line)
                            .center()
                            // Not on every letter, or it would start listening anew each time.
                            .on_focus_within_change(|s: &mut Panel, within, _| {
                                if !within {
                                    s.send(Msg::Phrased)
                                }
                            })
                            .child(field),
                    ),
                );
            }
            let status = if s.valid_phrases() {
                ""
            } else if s.start.text.trim().is_empty() || s.stop.text.trim().is_empty() {
                "Type both phrases"
            } else {
                "Use two different phrases"
            };
            options = options
                .child(divider(p))
                .child(line(p, status, "", None).child(button(p, "Done", |s| {
                    if s.valid_phrases() {
                        s.editing = false
                    }
                })));
            h += 159.;
        } else {
            options = options.child(divider(p)).child(
                row()
                    .size(388., 52.)
                    .px(14.)
                    .gap(8.)
                    .center_y()
                    .child(
                        label(
                            format!("Say “{}” or “{}”", prefs.start_phrase, prefs.stop_phrase),
                            14.,
                            480.,
                            p.ink,
                        )
                        .w(265.)
                        .truncate(),
                    )
                    .child(button(p, "Change", |s| s.editing = true)),
            );
            h += 53.;
        }
    }
    let quiet = match prefs.quiet_minutes {
        Some(1) => 0,
        Some(3) => 1,
        Some(_) => 2,
        None => 3,
    };
    options = options
        .child(divider(p))
        .child(
            line(
                p,
                "Turn off when quiet",
                "Saves your allowance",
                Some(&TIMER),
            )
            .child(opener(p, Menu::Quiet, QUIET[quiet])),
        )
        .child(divider(p))
        .child(toggle(
            p,
            "Show Othersky when it’s off",
            "Click the cloud to start",
            Some(&MOON),
            prefs,
            |s| &mut s.show_when_off,
        ));
    root = root.child(options);
    if s.tip {
        root=root.child(motion::fade(floating(el(),p)).key("tip").absolute(14.,110.).w(248.).px(13.).py(11.).child(label(format!("Muting stops it hearing you, but still uses your allowance. To stop using it, turn Othersky off{}.",match s.shortcuts.works(0){""=>String::new(),keys=>format!(" with {}",keys.replace('+'," + "))}),14.,460.,p.ink).w(222.).wrap()))
    }
    (root, h)
}
impl Panel {
    fn valid_phrases(&self) -> bool {
        let a = self.start.text.trim();
        let b = self.stop.text.trim();
        !a.is_empty() && !b.is_empty() && !a.eq_ignore_ascii_case(b)
    }
}
