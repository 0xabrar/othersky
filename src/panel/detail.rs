use super::*;
pub(super) fn detail(s: &Panel, p: Palette) -> (El, f32) {
    let st = &s.prefs;
    let mut root = col().w(388.).child(pictures::hero(
        s.page - 1,
        st,
        if s.page == 5 { s.t - s.trip.0 } else { s.t },
        p,
        s.voice,
    ));
    let height = match s.page {
        2 => {
            let (list, height) = microphones(s, p);
            root = root.child(list.mt(16.));
            260. + height
        }
        3 => {
            let one = s.devices.screens.len() <= 1;
            let mut rows = group(p).mt(15.);
            let desktops = match s.quirks.picker {
                Picker::Desktop(name) => Some(name),
                Picker::Person => None,
            };
            if let Some(name) = desktops {
                rows = rows.child(your_screen(s, p, name)).child(divider(p));
            } else if one {
                root = root.child(hint(p, "You have one screen, so it sees all of it.").mt(12.));
            } else {
                root = root
                    .child(screens(s, p).mt(12.))
                    .child(news(s, p, Topic::Screen));
            }
            root = root.child(rows.child(toggle(
                p,
                "Hear the computer’s sound",
                "Videos, calls and music",
                Some(&SPEAKER_HIGH),
                st,
                |v| &mut v.share_computer_sound,
            )));
            if desktops.is_some() {
                382.
            } else if one {
                349.
            } else {
                400. + s.devices.screens.len().min(4) as f32 * 42.
            }
        }
        4 => {
            let seg = segments(
                p,
                ["Small", "Medium", "Large"],
                match st.reply_size {
                    17 => 0,
                    24 => 2,
                    _ => 1,
                },
                |s, i| s.reply_size = [17, 20, 24][i],
            );
            let mut box_ = group(p).mt(12.).child(toggle(
                p,
                "Read replies aloud",
                "",
                Some(&SPEAKER_HIGH),
                st,
                |v| &mut v.read_aloud,
            ));
            if st.read_aloud {
                box_ = box_.child(divider(p)).child(picker(
                    p,
                    "Play through",
                    selected(&s.devices.speakers, &st.speaker),
                ));
            }
            root = root.child(seg.mt(16.)).child(box_);
            if st.read_aloud { 419. } else { 366. }
        }
        5 => {
            let idx = st.mouse_speed as usize;
            root = root.child(
                segments(p, pictures::SPEEDS, idx, |s, i| {
                    s.mouse_speed = [Speed::Easy, Speed::Balanced, Speed::Fastest][i]
                })
                .mt(16.),
            );
            302.
        }
        _ => {
            let n = s.level.unwrap_or(st.thinking) as usize;
            let pos = n as f32 * 112.;
            let purple = p.tint(5).1;
            let mut slider = group(p)
                .mt(16.)
                .h(76.)
                .child(
                    el().absolute(16., 24.)
                        .size(356., 6.)
                        .radius(3.)
                        .fill(p.ctl)
                        .child(el().size(pos + 10., 6.).radius(3.).fill(purple)),
                )
                .child(
                    el().absolute(16. + pos, 17.)
                        .size(20., 20.)
                        .radius(10.)
                        .fill(Color::WHITE)
                        .border(1., p.line)
                        .shadow(2., 5., Color::BLACK.alpha(0.2)),
                );
            for (i, name) in pictures::THINK.iter().enumerate() {
                slider = slider.child(
                    label(
                        *name,
                        14.,
                        if i == n { 600. } else { 400. },
                        if i == n { p.ink } else { p.sub },
                    )
                    .absolute([16., 124., 224., 341.][i], 46.),
                )
            }
            root = root
                .child(slider.on_drag(|s: &mut Panel, d, _| {
                    let i = ((d.x - 26.) / 112.).round().clamp(0., 3.) as usize;
                    let level = [
                        Thinking::None,
                        Thinking::Low,
                        Thinking::Medium,
                        Thinking::High,
                    ][i];
                    if d.phase == rune::Phase::Up {
                        s.level = None;
                        s.prefs.thinking = level;
                        s.save()
                    } else {
                        s.level = Some(level)
                    }
                }))
                .child(hint(p, "More thinking is slower, but better at hard tasks.").mt(10.))
                .child(news(s, p, Topic::Thinking))
                .child(group(p).mt(12.).child(toggle(
                    p,
                    "Plan with a second model",
                    "For long tasks you type. Uses more allowance.",
                    None,
                    st,
                    |v| &mut v.planner,
                )));
            466.
        }
    };
    (root, height)
}

/// The screen that was picked in a window of the desktop with this `name`. That window has to
/// open again for another one.
fn your_screen(s: &Panel, p: Palette, name: &str) -> El {
    if s.other_screen {
        let picked = format!("Picked in {name}’s window");
        line(p, "Your screen", &picked, Some(&MONITOR)).child(button(p, "Change", |s| {
            s.other_screen = false;
            s.send(Msg::OtherScreen)
        }))
    } else {
        line(
            p,
            "Your screen",
            &format!("{name} asks when you start"),
            Some(&MONITOR),
        )
    }
}

fn screens(s: &Panel, p: Palette) -> El {
    let mut list = col().w(388.);
    let choice = s
        .prefs
        .chosen(|id| s.devices.screens.iter().any(|d| d.id == id))
        .or(s.sees.as_ref())
        .or_else(|| s.devices.screens.first().map(|d| &d.id));
    for d in &s.devices.screens {
        let id = d.id.clone();
        let selected = choice == Some(&id);
        list = list.child(
            row()
                .size(388., 42.)
                .px(14.)
                .center_y()
                .hover(p.ctl)
                .role("radio")
                .checked(selected)
                .child(label(d.name.clone(), 15., 500., p.ink).w(328.).truncate())
                .child(label(if selected { "✓" } else { "○" }, 17., 500., p.on))
                .on_press(move |s: &mut Panel| {
                    s.prefs.screens = vec![id.clone()];
                    s.save();
                }),
        );
    }

    col()
        .w(388.)
        .gap(8.)
        .child(
            group(p)
                .h(s.devices.screens.len().min(4) as f32 * 42.)
                .clip_rounded(12.)
                .scroll(rune::ScrollSpec {
                    stick_bottom: false,
                })
                .child(list),
        )
        .child(hint(p, "Skydive sees only this screen."))
}
