use super::*;
pub(super) fn account(s: &Panel, p: Palette) -> (El, f32) {
    let (detail, action) = match &s.account {
        Account::Checking => ("Checking sign-in…", ""),
        Account::SignedOut => ("Sign in to start Othersky.", "Sign in"),
        Account::Expired => ("Your sign-in expired. Sign in again.", "Sign in"),
        Account::Unavailable => ("Couldn’t check sign-in.", "Retry"),
        Account::SigningIn => ("Finish signing in in your browser.", "Cancel"),
        Account::SignedIn(name) => (name.as_str(), "Sign out"),
    };
    let h = 60.;
    let mut row_ = row()
        .size(388., h)
        .center_y()
        .px(14.)
        .gap(10.)
        .child(icon(&USER_CIRCLE, 20.).color(p.sub))
        .child(
            col()
                .grow(1.)
                .child(label("ChatGPT", 15., 520., p.ink))
                .child(
                    label(detail.to_owned(), 13., 430., p.sub)
                        .max_w(226.)
                        .wrap(),
                ),
        );
    if s.account == Account::Unavailable {
        row_ = row_.child(button(p, action, |s| s.send(Msg::Refresh)));
    } else if !action.is_empty() {
        row_ = row_.child(button(p, action, |s| s.send(Msg::Account)));
    }
    let mut root = col().w(388.).child(group(p).child(row_));
    let mut height = h + 200.;
    if s.demo {
        height += 26.;
        root = root.child(hint(p, "Sign-in is pretend in this version.").mt(8.));
    }
    let mut startup = group(p)
        .mt(10.)
        .child(toggle(p, "Open at login", "", None, &s.prefs, |s| {
            &mut s.open_at_login
        }));
    // A line that couldn't be taken out still opens it, whatever the switch says.
    if (s.prefs.open_at_login || matches!(s.login, State::Stays(_)))
        && let Some((row, h)) = needs_line(s, p, [&s.login], true)
    {
        startup = startup.child(divider(p)).child(row);
        height += h;
    }
    let body = root.child(startup).child(group(p).mt(10.).child(
        line(p, "Quit Othersky", "", None).child(button(p, "Quit", |s| s.send(Msg::Quit(None)))),
    ));
    (body, height)
}
