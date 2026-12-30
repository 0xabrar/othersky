use super::*;
use std::{cell::RefCell, collections::BTreeMap, rc::Rc};

/// GNOME's settings, in memory. It takes the commands of `gsettings` and answers as it does.
#[derive(Default)]
struct Store {
    /// What somebody set, by schema and key. All else has its default.
    set: BTreeMap<(String, String), String>,
    writes: usize,
    /// The write that fails, counted from 1.
    broken: usize,
    locked: bool,
}
impl Store {
    fn run(&mut self, args: &[&str]) -> Option<String> {
        if ["set", "reset", "reset-recursively"].contains(&args[0]) {
            self.writes += 1;
            if self.writes == self.broken {
                return None;
            }
        }
        let at = |schema: &str, key: &str| (schema.to_owned(), key.to_owned());
        match args {
            ["get", schema, key] => {
                let default = if *key == LIST { "@as []" } else { "''" };
                let value = self.set.get(&at(schema, key));
                Some(format!("{}\n", value.map_or(default, String::as_str)))
            }
            ["set", schema, key, value] => {
                self.set.insert(at(schema, key), (*value).to_owned());
                Some(String::new())
            }
            ["reset", schema, key] => {
                self.set.remove(&at(schema, key));
                Some(String::new())
            }
            ["reset-recursively", schema] => {
                self.set.retain(|(s, _), _| s != schema);
                Some(String::new())
            }
            ["writable", ..] => Some(format!("{}\n", !self.locked)),
            ["list-recursively", "org.gnome.desktop.wm.keybindings"] => {
                Some("org.gnome.desktop.wm.keybindings close ['<Alt>F4']\n".into())
            }
            ["list-recursively", _] => Some(String::new()),
            _ => panic!("gsettings has no {args:?}"),
        }
    }
    fn custom(&mut self, name: &str, binding: &str, command: &str) {
        let schema = format!("{CUSTOM}:{FOLDER}{name}/");
        for (key, value) in [("binding", binding), ("command", command)] {
            let at = (schema.clone(), key.to_owned());
            self.set.insert(at, quoted(value));
        }
    }
    fn list(&mut self, list: &str) {
        self.set.insert((KEYS.into(), LIST.into()), list.into());
    }
    fn listed(&mut self) -> String {
        self.run(&["get", KEYS, LIST]).unwrap().trim().to_owned()
    }
    fn of(&mut self, name: &str, key: &str) -> String {
        let schema = format!("{CUSTOM}:{FOLDER}{name}/");
        value(&self.run(&["get", &schema, key]).unwrap()).unwrap()
    }
}
type Shared = Rc<RefCell<Store>>;
fn gnome(store: Store) -> (Shared, Gnome) {
    let store = Rc::new(RefCell::new(store));
    let shared = store.clone();
    let run = move |args: &[&str]| shared.borrow_mut().run(args);
    let gnome = Gnome {
        run: Box::new(run),
        last: Default::default(),
    };
    (store, gnome)
}
fn pair(a: &str, b: &str) -> Pair {
    [a, b].map(String::from)
}
fn set(keys: &str) -> State {
    State::Set(keys.into())
}
const A: &str = "Ctrl+Alt+A";
const M: &str = "Ctrl+Alt+M";

#[test]
fn nothing_is_written_before_the_person_adds_it() {
    let (store, mut gnome) = gnome(Store::default());
    let states = gnome.states(&pair(A, M), false);
    for (state, command) in states.iter().zip(["--toggle", "--mute"]) {
        let State::Addable(line) = state else {
            panic!("{state:?}")
        };
        assert!(line.text.ends_with(command), "{}", line.text);
        assert_eq!((line.desktop, line.in_settings), ("GNOME", true));
    }
    assert_eq!(store.borrow().writes, 0);
    assert_eq!(gnome.states(&pair(A, M), true), [set(A), set(M)]);
    // The next start finds them, and has nothing to write.
    let writes = store.borrow().writes;
    gnome.last = Default::default();
    assert_eq!(gnome.states(&pair(A, M), false), [set(A), set(M)]);
    // Other keys wait for the person again, and the old ones go on working.
    let states = gnome.states(&pair("Super+J", M), false);
    assert!(matches!(states, [State::Addable(_), State::Set(_)]));
    assert_eq!(store.borrow().writes, writes);
    let binding = store.borrow_mut().of("othersky-toggle", "binding");
    assert_eq!(binding, "<Control><Alt>a");
}

#[test]
fn ours_come_and_go_and_all_others_stay_as_they_are() {
    let odd = r#"['/other/place/', "/it's/odd/", '/org/gnome/custom, two/', '/back\\slash/']"#;
    for list in ["", "['/org/custom0/']", "['/b/', '/a/']", odd] {
        let mut before = Store::default();
        before.custom("custom0", "<Super>t", "foot");
        if !list.is_empty() {
            before.list(list)
        }
        let original = before.set.clone();
        let (store, mut gnome) = gnome(before);
        assert_eq!(gnome.states(&pair(A, M), true), [set(A), set(M)]);
        let listed = store.borrow_mut().listed();
        let ours = format!("'{FOLDER}othersky-toggle/', '{FOLDER}othersky-mute/']");
        let theirs = list.trim_end_matches(']');
        let comma = if list.is_empty() { "[" } else { ", " };
        assert_eq!(listed, format!("{theirs}{comma}{ours}"));
        for (name, keys, command) in [
            ("othersky-toggle", "<Control><Alt>a", "--toggle"),
            ("othersky-mute", "<Control><Alt>m", "--mute"),
        ] {
            let mut store = store.borrow_mut();
            assert_eq!(store.of(name, "binding"), keys);
            assert!(store.of(name, "command").ends_with(command));
            assert!(!store.of(name, "name").is_empty());
        }
        // One changes, then one goes, then the other.
        assert_eq!(gnome.states(&pair("F9", M), true), [set("F9"), set(M)]);
        assert_eq!(store.borrow_mut().of("othersky-toggle", "binding"), "F9");
        let states = gnome.states(&pair("", M), false);
        assert_eq!(states, [State::NotSet, set(M)]);
        let listed = store.borrow_mut().listed();
        assert!(!listed.contains("toggle") && listed.contains("mute"));
        let states = gnome.states(&pair("", ""), false);
        assert_eq!(states, [State::NotSet, State::NotSet]);
        assert_eq!(store.borrow().set, original);
    }
}

#[test]
fn keys_of_somebody_else_are_taken() {
    let mut before = Store::default();
    before.custom("custom0", "<Primary><Alt>k", "foot");
    before.list(&format!("['{FOLDER}custom0/']"));
    let (store, mut gnome) = gnome(before);
    for keys in ["Ctrl+Alt+K", "Alt+F4"] {
        for add in [false, true] {
            let states = gnome.states(&pair(keys, ""), add);
            assert_eq!(states, [State::Taken, State::NotSet], "{keys}");
        }
    }
    assert_eq!(gnome.states(&pair(A, A), true), [const { State::Taken }; 2]);
    assert_eq!(store.borrow().writes, 0);
    // One that isn't in the list does nothing.
    store.borrow_mut().list("@as []");
    let states = gnome.states(&pair("Ctrl+Alt+K", ""), false);
    assert!(matches!(states[0], State::Addable(_)));
}

#[test]
fn a_shortcut_the_person_added_is_ours_to_use_and_theirs_to_take_out() {
    let mut before = Store::default();
    before.custom(
        "custom0",
        "<Control><Alt>a",
        "'/home/a b/othersky' --toggle",
    );
    before.list(&format!("['{FOLDER}custom0/']"));
    let (store, mut gnome) = gnome(before);
    assert_eq!(gnome.states(&pair(A, ""), false), [set(A), State::NotSet]);
    let states = gnome.states(&pair("", A), false);
    assert_eq!(states[1], State::Taken);
    gnome.states(&pair(A, ""), false);
    let states = gnome.states(&pair("", ""), false);
    let State::Stays(line) = &states[0] else {
        panic!("{states:?}")
    };
    assert_eq!(line.text, "'/home/a b/othersky' --toggle");
    assert_eq!(store.borrow().writes, 0);
}

#[test]
fn the_two_can_trade_their_keys() {
    let (store, mut gnome) = gnome(Store::default());
    gnome.states(&pair(A, M), true);
    assert_eq!(gnome.states(&pair(M, A), true), [set(M), set(A)]);
    let mut store = store.borrow_mut();
    assert_eq!(store.of("othersky-toggle", "binding"), "<Control><Alt>m");
    assert_eq!(store.of("othersky-mute", "binding"), "<Control><Alt>a");
}

#[test]
fn a_failed_write_undoes_the_ones_before_it() {
    let mut start = Store::default();
    start.list("['/a/']");
    let (store, mut first) = gnome(start);
    first.states(&pair(A, ""), true);
    let original = store.borrow().set.clone();
    for (keys, add) in [(pair("F9", M), true), (pair("", ""), false)] {
        let mut failures = 0;
        for broken in 1.. {
            let (store, mut gnome) = gnome(Store {
                set: original.clone(),
                broken,
                ..Default::default()
            });
            gnome.states(&pair(A, ""), false);
            let states = gnome.states(&keys, add);
            if store.borrow().writes < broken {
                assert!(matches!(states[0], State::Set(_) | State::NotSet));
                break;
            }
            failures += 1;
            assert_eq!(store.borrow().set, original, "write {broken} for {keys:?}");
            if add {
                assert!(matches!(states, [State::Failed(_), State::Failed(_)]));
            } else {
                // It still works, so it stays in sight.
                assert!(matches!(states, [State::Stays(_), State::NotSet]));
            }
        }
        assert!(failures > 1);
    }
}

#[test]
fn settings_that_cannot_be_read_or_written_are_left_alone() {
    for (list, locked) in [
        ("nonsense", false),
        ("['/a/' '/b/']", false),
        ("['/a/']", true),
    ] {
        let mut before = Store {
            locked,
            ..Default::default()
        };
        before.list(list);
        let (store, mut gnome) = gnome(before);
        for add in [false, true] {
            let states = gnome.states(&pair(A, ""), add);
            assert!(matches!(states, [State::ByHand(_), State::NotSet]));
        }
        assert_eq!(store.borrow().writes, 0);
    }
}

#[test]
fn text_survives_the_way_gsettings_writes_it() {
    for text in ["", "a b", "it's", r"back\slash", "say \"it's\""] {
        assert_eq!(value(&quoted(text)).as_deref(), Some(text));
    }
    assert_eq!(value("\"it's\"\n").as_deref(), Some("it's"));
    assert_eq!(value("uint32 5"), None);
    assert_eq!(items("@as []"), Some(vec![]));
    assert_eq!(items("['a']"), Some(vec!["'a'"]));
}
#[test]
fn keys_have_the_names_that_gnome_knows() {
    for (keys, binding) in [
        (A, "<Control><Alt>a"),
        ("Super+Shift+PageDown", "<Super><Shift>Page_Down"),
        ("Super+,", "<Super>comma"),
        ("F9", "F9"),
    ] {
        assert_eq!(accelerator(keys), binding);
    }
}

#[test]
#[ignore = "run with tests/gsettings.sh"]
fn the_real_gsettings_does_the_same() {
    // Never the settings of a real desktop.
    assert_eq!(std::env::var("GSETTINGS_BACKEND").unwrap(), "keyfile");
    assert!(
        std::env::var("XDG_CONFIG_HOME")
            .unwrap()
            .starts_with("/tmp/")
    );
    let run = |args: &[&str]| gsettings(args).unwrap_or_else(|| panic!("{args:?}"));
    let theirs = format!("{FOLDER}custom0/");
    let schema = format!("{CUSTOM}:{theirs}");
    let odd = r#"sh -c 'echo "it\'s" \\ done'"#;
    for seeded in [false, true] {
        if seeded {
            run(&["set", &schema, "binding", &quoted("<Primary><Alt>k")]);
            run(&["set", &schema, "command", &quoted(odd)]);
            run(&["set", KEYS, LIST, &format!("['{theirs}']")]);
            assert_eq!(value(&run(&["get", &schema, "command"])).unwrap(), odd);
        }
        let all = || {
            let ours = [0, 1].map(|i| run(&["list-recursively", &format!("{CUSTOM}:{}", path(i))]));
            let list = run(&["get", KEYS, LIST]);
            (list, run(&["list-recursively", &schema]), ours)
        };
        let before = all();
        let mut gnome = open().unwrap();
        assert!(!gnome.in_use());
        let states = gnome.states(&pair(A, "Ctrl+Alt+K"), false);
        assert!(matches!(states[0], State::Addable(_)));
        assert_eq!(states[1] == State::Taken, seeded);
        assert_eq!(all(), before);
        assert_eq!(gnome.states(&pair(A, M), true), [set(A), set(M)]);
        assert!(gnome.in_use());
        assert_eq!(gnome.states(&pair(M, A), true), [set(M), set(A)]);
        let mut next = open().unwrap();
        assert_eq!(next.states(&pair(M, A), false), [set(M), set(A)]);
        let states = next.states(&pair("", ""), false);
        assert_eq!(states, [State::NotSet, State::NotSet]);
        assert_eq!(all(), before);
    }
}
