//! The two shortcuts, and what the person still has to do for them. Every desktop gets the same
//! rows, drawn from [`State`] alone.
use super::*;
use crate::keycaps::{self, Stage};
use rune::KeyEvent;

fn split(shortcut: &str) -> Vec<String> {
    shortcut
        .split('+')
        .filter(|k| !k.is_empty())
        .map(String::from)
        .collect()
}
impl Panel {
    pub fn open_failed(&mut self, file: &std::path::Path) {
        if self.lines.first().and_then(|line| line.file.as_deref()) == Some(file) {
            self.open_failed = true;
        }
    }

    /// A new shortcut is being pressed in one of the two rows.
    pub fn record(&mut self, r: &Recorder) {
        self.recording = Some(r.mute);
        self.added = None;
        let stage = if r.problem.is_empty() {
            Stage::Recording
        } else {
            Stage::Refused(r.problem.clone())
        };
        self.keycaps[r.mute as usize].set(r.caps.clone(), r.held_keys(), stage)
    }
    /// The rows show the shortcuts again. `new` are the rows that were changed just now.
    pub fn rest(&mut self, new: [bool; 2]) {
        self.recording = None;
        for (which, &new) in new.iter().enumerate() {
            let row = self.shortcuts.row(which);
            let (keys, stage) = match &row.state {
                State::Set(name) if new => (name, Stage::Saved),
                State::Set(name) => (name, Stage::Resting),
                State::Waiting => (&row.keys, Stage::Waiting),
                _ => (&row.keys, Stage::Resting),
            };
            let keys = split(keys);
            self.keycaps[which].set(keys, vec![], stage);
        }
        // Nothing else will do it, so show the new line right away.
        if self.page == 1 && self.lines.is_empty() {
            let states = [0, 1].map(|i| {
                if new[i] {
                    &self.shortcuts.row(i).state
                } else {
                    &State::NotSet
                }
            });
            self.show(by_hand(states), false)
        }
    }
    fn show(&mut self, lines: Vec<Line>, taking_out: bool) {
        self.copied = false;
        self.lines = lines;
        self.taking_out = taking_out;
    }
    /// Keys go to the shortcut being chosen. On X11 they never get here, because the keyboard is
    /// held elsewhere.
    pub fn press(&mut self, event: &KeyEvent, tx: &mut Tx) -> bool {
        if self.recording.is_none() {
            return false;
        }
        if !tx.key_repeat() {
            let (key, state, down) = keys::pressed(event, tx.key_base());
            self.send(Msg::Pressed(key, state, down));
        }
        true
    }
    /// The keys go to another window now.
    pub fn stop_listening(&self) {
        if self.recording.is_some() && self.quirks.sees == Sees::OurWindows {
            self.send(Msg::Cancel)
        }
    }
}
fn by_hand<const N: usize>(states: [&State; N]) -> Vec<Line> {
    states
        .into_iter()
        .filter_map(|state| match state {
            State::ByHand(line) => Some(line.clone()),
            _ => None,
        })
        .collect()
}
fn staying<const N: usize>(states: [&State; N]) -> Vec<Line> {
    states
        .into_iter()
        .filter_map(|state| match state {
            State::Stays(line) => Some(line.clone()),
            _ => None,
        })
        .collect()
}
fn addable<const N: usize>(states: [&State; N]) -> Vec<Line> {
    states
        .into_iter()
        .filter_map(|state| match state {
            State::Addable(line) => Some(line.clone()),
            _ => None,
        })
        .collect()
}
/// The rows, what is left to do, and a word about it. Also says how tall they are.
pub(super) fn shortcuts(s: &Panel, p: Palette) -> (El, f32) {
    let states = s.shortcuts.rows().map(|row| &row.state);
    let mut rows = group(p)
        .child(shortcut(s, p, false))
        .child(divider(p))
        .child(shortcut(s, p, true));
    let mut height = 105.;
    // The phrases need the room while they are being changed.
    if !s.editing
        && let Some((row, h)) = needs_line(s, p, states, false)
    {
        rows = rows.child(divider(p)).child(row);
        height += h;
    }
    (col().child(rows).child(word(s, p, states).mt(9.)), height)
}
/// The row under what it belongs to, where the desktop needs a line in its config.
pub(super) fn needs_line<const N: usize>(
    s: &Panel,
    p: Palette,
    states: [&State; N],
    login: bool,
) -> Option<(El, f32)> {
    let stay = staying(states);
    if let Some(&Line { desktop, .. }) = stay.first() {
        let name = format!("Couldn’t take it out of {desktop}");
        let show = face(p, "Show").on_press(move |s: &mut Panel| s.show(stay.clone(), true));
        return Some((line(p, &name, "It still works", None).child(show), 61.));
    }
    let to_add = addable(states);
    if let Some(&Line { desktop, .. }) = to_add.first() {
        let them = if to_add.len() > 1 { "them" } else { "it" };
        let add = face(p, "Add").on_press(move |s: &mut Panel, tx: &mut Tx| {
            s.added = Some(desktop);
            let at = clicked(tx);
            s.send(if login {
                Msg::AddLogin(at)
            } else {
                Msg::Add(at)
            })
        });
        let name = format!("Add {them} to {desktop}");
        let why = format!("{desktop} keeps its own list");
        return Some((line(p, &name, &why, None).child(add), 61.));
    }
    // It stays in place of Add, so nothing below moves under a pointer that just clicked there.
    if let Some(desktop) = s.added
        && (login || states.iter().any(|state| matches!(state, State::Set(_))))
        && states
            .iter()
            .all(|state| matches!(state, State::Set(_) | State::NotSet))
    {
        let why = if login {
            "It opens when you log in"
        } else {
            "It works from any app"
        };
        let tick = label("✓", 17., 500., p.good);
        return Some((
            line(p, &format!("Added to {desktop}"), why, None).child(tick),
            61.,
        ));
    }
    let lines = by_hand(states);
    let name = match lines.first()?.desktop {
        "" => "The command for your desktop".into(),
        desktop => format!("The line for your {desktop} config"),
    };
    let show = face(p, "Show").on_press(move |s: &mut Panel| s.show(lines.clone(), false));
    Some((line(p, &name, "", None).child(show), 53.))
}
fn word(s: &Panel, p: Palette, states: [&State; 2]) -> El {
    let has = |wanted: fn(&State) -> bool| states.iter().any(|state| wanted(state));
    let failed = states.iter().find_map(|state| match state {
        State::Failed(why) => Some(why.as_str()),
        _ => None,
    });
    let yours = addable(states);
    let them = if yours.len() > 1 { "them" } else { "it" };
    if s.recording.is_some() {
        hint(p, "Esc to cancel, Backspace to clear")
    } else if has(|state| *state == State::Taken) {
        hint(p, "Already used. Try other keys.").color(p.bad)
    } else if let Some(why) = failed {
        hint(p, why).color(p.bad).max_w(376.).truncate()
    } else if has(|state| *state == State::Waiting) {
        hint(p, "Your desktop may ask you first.")
    } else if let Some(line) = &s.shortcuts.leftover {
        let place = match line.desktop {
            "" => "settings".into(),
            desktop => format!("{desktop} config"),
        };
        hint(p, &format!("Take its line out of your {place} too."))
    } else if !yours.is_empty() {
        row()
            .child(hint(p, "Or "))
            .child(
                col()
                    .child(hint(p, &format!("add {them} yourself")).ml(0.))
                    .child(el().w_full().h(1.).fill(p.sub))
                    .on_press(move |s: &mut Panel| s.show(yours.clone(), false)),
            )
            .child(hint(p, ".").ml(0.))
    } else if has(|state| matches!(state, State::Stays(_)))
        || s.added.is_some() && has(|state| matches!(state, State::Set(_)))
    {
        // The row above says it already.
        hint(p, "")
    } else if states == [&State::NotSet; 2] {
        hint(p, "Click, then press the keys you want.")
    } else if has(|state| matches!(state, State::ByHand(_))) {
        hint(p, "Works from any app once you’ve added it.")
    } else if s.quirks.sees == Sees::OurWindows {
        hint(p, "Works from any app.")
    } else if has(|state| *state == State::NotSet) {
        hint(p, "Works from any app. Press Esc twice to stop a task.")
    } else {
        hint(p, "Both work from any app. Press Esc twice to stop a task.")
    }
}
fn shortcut(s: &Panel, p: Palette, mute: bool) -> El {
    let mut title = row().center_y().gap(5.).child(label(
        if mute { "Mute" } else { "Turn on and off" },
        15.,
        520.,
        p.ink,
    ));
    if mute {
        title = title.child(
            icon(&INFO, 16.)
                .color(p.sub)
                .on_hover_change(|s: &mut Panel, h, _| s.tip = h)
                .on_press(|s: &mut Panel| s.tip = !s.tip),
        )
    }
    let hovered = s.hover == Some(mute) && s.recording.is_none();
    let edge = if s.recording == Some(mute) {
        p.on
    } else {
        Color::TRANSPARENT
    };
    el().size(388., keycaps::HEIGHT)
        .radius(10.)
        .px(14.)
        .border(2., edge)
        .hover(p.ctl)
        .on_hover_change(move |s: &mut Panel, h, _| s.hover = h.then_some(mute))
        .child(s.keycaps[mute as usize].view(title, hovered, p))
        .on_press(move |s: &mut Panel| s.send(Msg::Record(mute)))
}

/// Letters that fit on one line of the box. Fixed, so the card knows its height.
const FIT: usize = 48;
const LINE: f32 = 18.;
/// What the person adds themselves, in place of the page.
pub(super) fn lines(s: &Panel, p: Palette) -> (El, f32) {
    let Line {
        desktop,
        file,
        in_settings,
        ..
    } = &s.lines[0];
    let several = s.lines.len() > 1;
    let these = if several { "these" } else { "this" };
    let whose = match *desktop {
        "" => "your desktop’s".into(),
        desktop => format!("{desktop}’s"),
    };
    let what = match (in_settings, s.taking_out) {
        (true, false) => {
            let commands = if several { "commands" } else { "command" };
            format!("Add {these} {commands} in {whose} keyboard settings.")
        }
        (true, true) => format!("Take {these} out of {whose} keyboard settings."),
        (false, false) => format!("Add {these} to your {desktop} config."),
        (false, true) => format!("Take {these} out of your {desktop} config."),
    };
    let mut code = col().w(388.).px(14.).py(13.).gap(8.);
    let mut height = 26. - 8.;
    for line in &s.lines {
        let mut whole = col();
        let parts = wrapped(&line.text, FIT);
        height += LINE * parts.len() as f32 + 8.;
        for part in parts {
            let style = TextStyle::new(12., 450.).mono().lh(LINE);
            whole = whole.child(rune::text(part).font(style).color(p.ink))
        }
        code = code.child(whole)
    }
    let mut buttons = row()
        .size(388., 52.)
        .px(14.)
        .gap(8.)
        .center_y()
        .child(el().grow(1.));
    if let Some(file) = file.clone() {
        if s.open_failed {
            buttons = buttons.child(label("Couldn’t open file", 13., 450., p.ink));
        }
        let open = move |s: &mut Panel, tx: &mut Tx| {
            s.open_failed = false;
            s.send(Msg::OpenConfig(file.clone(), clicked(tx)))
        };
        buttons = buttons.child(face(p, "Open file").on_press(open))
    }
    let all: Vec<_> = s.lines.iter().map(|line| line.text.as_str()).collect();
    let all = all.join("\n");
    let copy = move |s: &mut Panel, tx: &mut Tx| {
        tx.copy(all.clone());
        s.copied = true
    };
    buttons = buttons.child(face(p, if s.copied { "Copied" } else { "Copy" }).on_press(copy));
    let what = hint(p, &what);
    let body = group(p)
        .mt(10.)
        .child(code)
        .child(divider(p))
        .child(buttons);
    (
        col().w(388.).child(what).child(body),
        60. + 28. + height + 53. + 18.,
    )
}
/// Cut at spaces where that is possible. Only for the eye: Copy has the line whole.
fn wrapped(text: &str, fit: usize) -> Vec<String> {
    let mut lines = vec![String::new()];
    for word in text.split_inclusive(' ') {
        let mut word: Vec<char> = word.chars().collect();
        let now = lines.last().unwrap().chars().count();
        let bare = word.iter().filter(|c| **c != ' ').count();
        if now > 0 && now + bare > fit {
            lines.push(String::new())
        }
        while word.iter().filter(|c| **c != ' ').count() > fit {
            let rest = word.split_off(fit);
            lines.last_mut().unwrap().extend(word);
            lines.push(String::new());
            word = rest;
        }
        lines.last_mut().unwrap().extend(word)
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(desktop: &'static str) -> Line {
        Line {
            text: "x".into(),
            desktop,
            file: None,
            in_settings: desktop.is_empty(),
        }
    }

    #[test]
    fn a_long_line_is_cut_for_the_eye_only() {
        let line = "bindsym --no-repeat Ctrl+Alt+a exec /home/someone/.local/share/othersky/bin/othersky --toggle";
        let parts = wrapped(line, FIT);
        assert_eq!(parts.concat(), line);
        assert!(parts.iter().all(|part| part.trim_end().len() <= FIT));
        assert_eq!(parts[0], "bindsym --no-repeat Ctrl+Alt+a exec ");
        assert_eq!(wrapped(&"a".repeat(100), FIT).len(), 3);
    }
    #[test]
    fn only_a_line_nobody_else_adds_opens_by_itself() {
        let (bus, _) = std::sync::mpsc::channel();
        let mut s = Panel::new(
            bus,
            Settings::default(),
            true,
            Default::default(),
            Quirks::of(Desktop::X11),
        );
        s.page = 1;
        for (state, shown) in [
            (State::Addable(line("Niri")), false),
            (State::Set("Super+K".into()), false),
            (State::Taken, false),
            (State::ByHand(line("Sway")), true),
        ] {
            let asked = s.shortcuts.attempt(0, "Super+K");
            let new = s.shortcuts.answer(&asked, [state, State::NotSet]);
            s.rest(new);
            assert_eq!(!s.lines.is_empty(), shown);
        }
        // Taking the other one away doesn't bring its line back.
        s.lines.clear();
        let asked = s.shortcuts.attempt(1, "");
        let new = s
            .shortcuts
            .answer(&asked, [State::ByHand(line("Sway")), State::NotSet]);
        s.rest(new);
        assert!(s.lines.is_empty());
    }
}
