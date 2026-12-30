//! What the pill says: Skydive's own short title and nothing else. Only a plain instruction becomes
//! "Tab to …", and every other title is shown as it came.

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Words {
    pub says: String,
    /// The words do not say what Tab does, so this has to.
    pub hint: Option<&'static str>,
}

const HINT: &str = "Tab to allow";
/// Ways to ask for leave that change nothing about what is asked.
const ASKING: [&str; 11] = [
    "please ",
    "should i ",
    "shall i ",
    "can i ",
    "may i ",
    "do you want me to ",
    "would you like me to ",
    "want me to ",
    "ok to ",
    "okay to ",
    "ready to ",
];
/// These are not also the name of a thing, so what follows can only be what is done.
const VERBS: &str = " accept add allow apply archive buy confirm continue create delete deploy \
    disable discard download edit enable erase forward install invite join merge move overwrite \
    pay press proceed publish remove rename replace reply restart save send submit uninstall \
    unsubscribe upload ";
/// These can be: "Order total" is not an order. They need a word after them that settles it.
const NAMES_TOO: &str = " book call cancel change close copy email mark message open order post \
    print run share sign start stop transfer turn update ";
const SETTLES: &str = " a all an her his it my our that the their them these this those your ";
/// A sentence with one of these says something, or offers a choice. Yes would not be an answer.
const NOT_PLAIN: &str = " are can could didn’t do does don’t had has have how if is no not or \
    should was were what whether which why will would ";

fn among(list: &str, word: &str) -> bool {
    !word.is_empty() && list.contains(&format!(" {word} "))
}
/// The instruction in a title, starting with its verb, or nothing when it is not a plain one.
fn instruction(title: &str) -> Option<String> {
    let mut rest = title.trim_end_matches(['?', '!', '.', ' ']);
    for asking in ASKING {
        if rest
            .get(..asking.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(asking))
        {
            rest = rest[asking.len()..].trim_start();
            break;
        }
    }
    let lower = rest.to_lowercase().replace('\'', "’");
    let mut words = lower.split_whitespace();
    let (verb, next) = (words.next()?, words.next().unwrap_or_default());
    let settled = among(SETTLES, next) || next.starts_with(|c: char| c.is_ascii_digit());
    let plain = among(VERBS, verb) || among(NAMES_TOO, verb) && settled;
    if !plain || lower.split_whitespace().any(|w| among(NOT_PLAIN, w)) {
        return None;
    }
    Some(verb.to_owned() + &rest[verb.len()..])
}
pub fn words(title: &str, tab: bool) -> Words {
    let title = match title.trim() {
        "" => "Go ahead?",
        title => title,
    };
    if !tab {
        let mut says = title.to_owned();
        if title
            .get(..7)
            .is_some_and(|s| s.eq_ignore_ascii_case("tab to "))
        {
            let mut body = title[7..].trim().chars();
            says = match body.next() {
                Some(first) => format!("{}{}", first.to_uppercase(), body.as_str()),
                None => "Go ahead?".into(),
            };
        }
        if !says.contains('?') && instruction(&says).is_some() {
            says = format!("{}?", says.trim_end_matches(['.', '!']));
        }
        return Words { says, hint: None };
    }
    let as_it_is = |hint| Words {
        says: title.to_owned(),
        hint,
    };
    if title
        .get(..7)
        .is_some_and(|start| start.eq_ignore_ascii_case("tab to "))
    {
        return as_it_is(None);
    }
    // "Delete 3 files? This cannot be undone." asks first and warns after.
    let asks = title.split_once("? ").map_or(title, |(asks, _)| asks);
    match instruction(asks) {
        Some(does) => Words {
            says: format!("Tab to {does}"),
            hint: None,
        },
        None => as_it_is(Some(HINT)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plain_instruction_follows_tab_to() {
        for (title, says) in [
            ("Send this email?", "Tab to send this email"),
            ("Press the button?", "Tab to press the button"),
            (
                "Pay $1,240.00 to Acme Ltd?",
                "Tab to pay $1,240.00 to Acme Ltd",
            ),
            (
                "Should I delete these 3 files?",
                "Tab to delete these 3 files",
            ),
            ("Please confirm the booking", "Tab to confirm the booking"),
            ("Book 2 seats on Friday?", "Tab to book 2 seats on Friday"),
            ("Continue?", "Tab to continue"),
        ] {
            assert_eq!(words(title, true).says, says);
            assert_eq!(words(title, true).hint, None);
        }
    }

    #[test]
    fn anything_else_is_shown_as_it_came() {
        for title in [
            "Are you sure?",
            "Order total $45?",
            "Post is ready?",
            "Cancel?",
            "Send now or save a draft?",
            "Delete the file if it is empty?",
            "Don't send this email?",
            "Send it without saving, not deleting?",
            "Diese E-Mail senden?",
            "¿Enviar este correo?",
            "このメールを送信しますか？",
            "هل تريد إرسال هذا البريد؟",
            "Action confirmation requested",
            "Sending this email",
        ] {
            let w = words(title, true);
            assert_eq!((w.says.as_str(), w.hint), (title, Some(HINT)));
        }
    }

    #[test]
    fn a_title_that_names_the_key_already_is_left_alone() {
        let w = words("Tab to send email now", true);
        assert_eq!((w.says.as_str(), w.hint), ("Tab to send email now", None));
    }

    #[test]
    fn it_stays_short_and_exact() {
        let w = words("Delete 3 files? This cannot be undone.", true);
        assert_eq!(w.says, "Tab to delete 3 files");
        assert_eq!(words("  ", true).says, "Go ahead?");
        // The address keeps its capitals and its dots.
        assert_eq!(
            words("Send to Dr. Kim at A.B@example.com?", true).says,
            "Tab to send to Dr. Kim at A.B@example.com"
        );
    }
}

#[test]
fn without_tab_the_pill_asks_plainly() {
    for title in [
        "Send this email?",
        "Send this email",
        "Tab to send this email",
    ] {
        let w = words(title, false);
        assert_eq!(w.says, "Send this email?");
        assert_eq!(w.hint, None);
    }
    assert_eq!(
        words("Delete 3 files? This cannot be undone.", false).says,
        "Delete 3 files? This cannot be undone."
    );
}
