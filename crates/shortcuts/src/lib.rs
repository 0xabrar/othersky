//! The shortcuts that work from any app: what each one is doing now, and how this desktop is asked
//! for it. The settings draw only the [`State`] and know no desktops.
mod chord;
mod config;
mod gnome;
mod hotkey;
mod lines;
mod portal;
mod x11;
use anyhow::{Result, ensure};
pub use chord::{MODS, authorized, name, valid_shortcut};
use othersky_core::Desktop;
use othersky_desktops::{OwnKeys, Quirks};
pub use portal::Held;
use std::{
    path::PathBuf,
    sync::{
        Arc,
        mpsc::{Sender, channel},
    },
    thread,
};
pub use x11::{key_names, real_devices, repeats};

/// The two shortcuts, always in this order: turn on and off, then mute. "" is none.
pub type Pair = [String; 2];
/// The command each one runs, without the dashes.
const COMMANDS: [&str; 2] = ["toggle", "mute"];

#[derive(Clone, Debug, Default, PartialEq)]
pub enum State {
    #[default]
    NotSet,
    /// Asked, and the desktop hasn't answered. It may be showing a window of its own.
    Waiting,
    /// The desktop has confirmed it. Holds its own name for the keys, as "Ctrl+Alt+A".
    Set(String),
    /// Something else has these keys.
    Taken,
    /// We can put this line in the desktop's config once the person clicks Add.
    Addable(Line),
    /// Only the person can add this line.
    ByHand(Line),
    /// Clearing it failed, so it still works. Only the person can take this line out.
    Stays(Line),
    /// Why it didn't work, as a short sentence for the person.
    Failed(String),
}
/// What a desktop needs in its own config, or the plain command where it has no such file.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub text: String,
    /// The desktop as the person knows it, or "" for one we have no line for.
    pub desktop: &'static str,
    pub file: Option<PathBuf>,
    /// It is a command for the desktop's keyboard settings, and not a line for a config file.
    pub in_settings: bool,
}

/// One way to get shortcuts from a desktop. It lives on a thread of its own, so it may take its
/// time, and nothing makes one before the person has a shortcut.
trait Route {
    /// Make these the shortcuts, and report a state for both. This also runs at every start, so a
    /// desktop that still has them must not ask the person again. When new keys are refused, the
    /// old ones go on working.
    fn set(&mut self, keys: &Pair, report: Report);
    /// The person clicked Add after [`State::Addable`].
    fn add(&mut self, keys: &Pair, report: Report) {
        self.set(keys, report)
    }
}
/// The first that this desktop really offers, found by trying and not by its name.
fn find(quirks: &Quirks) -> Box<dyn Route> {
    hotkey::open()
        .or_else(|| portal_or_settings(quirks.own_keys?))
        .or_else(config::open)
        .unwrap_or_else(|| Box::new(ByHand))
}

/// GNOME got shortcuts in its portal after 46. Before that they go into its own settings. Once ours
/// are there they stay there, also after an update to a GNOME that has the portal: they go on
/// working, and nobody is asked again.
fn portal_or_settings(kept: OwnKeys) -> Option<Box<dyn Route>> {
    let mut settings = match kept {
        OwnKeys::InSettings => gnome::open(),
        OwnKeys::InService => None,
    };
    if let Some(ours) = settings.take_if(|s| s.in_use()) {
        return Some(Box::new(ours));
    }
    match portal::open(kept) {
        Ok(portal) => Some(portal),
        Err(why) if portal::missing(&why) => Some(Box::new(settings?)),
        Err(_) => None,
    }
}

/// What a desktop says, at once or much later.
pub enum Answer {
    /// What became of the keys it was asked for.
    States(Pair, [State; 2]),
    /// One of them was used: 0 or 1, as in [`Pair`]. `real` is false when a program pressed the
    /// keys, as Skydive can. Only X11 tells.
    Pressed { which: usize, real: bool },
    /// Whether it needs a line to open othersky at login.
    Login(State),
}
type Tell = Arc<dyn Fn(Answer) + Send + Sync>;

/// How a route answers. Keep the last one, for changes and presses that come later.
#[derive(Clone)]
struct Report {
    tell: Tell,
    asked: Pair,
}
impl Report {
    fn states(&self, states: [State; 2]) {
        (self.tell)(Answer::States(self.asked.clone(), states))
    }
    fn pressed(&self, which: usize) {
        (self.tell)(Answer::Pressed { which, real: true })
    }
}

enum Ask {
    Set(Pair),
    Add(Pair),
    Login(Login),
}
/// What to do about the line that opens othersky at login.
pub enum Login {
    Look,
    Add,
    Remove,
}
/// Two actions can't share their keys.
pub fn used_here(which: usize) -> String {
    let action = ["turn on and off", "mute"][which];
    format!("Used by Othersky to {action}")
}

enum Way {
    /// Answers at once.
    X11(x11::Grabs),
    /// Answers later, from a thread of its own.
    Asked(Sender<Ask>),
}
/// This desktop's shortcuts. X11 answers while it is asked, and the others later with an
/// [`Answer`]. Whoever uses this needn't know which: [`Global::shown`] is always up to date.
pub struct Global {
    pub shown: Shortcuts,
    way: Way,
}
impl Global {
    pub fn open(
        wanted: &Pair,
        quirks: &'static Quirks,
        tell: impl Fn(Answer) + Send + Sync + 'static,
    ) -> Result<Self> {
        let tell: Tell = Arc::new(tell);
        let mut shown = Shortcuts::new(wanted);
        let way = if Desktop::current().wayland() {
            let desktop = listen(tell, quirks);
            // Nothing is asked of the desktop until there is a shortcut.
            if wanted.iter().any(|k| !k.is_empty()) {
                let _ = desktop.send(Ask::Set(wanted.clone()));
            }
            Way::Asked(desktop)
        } else {
            let grabs = x11::Grabs::open(tell)?;
            let states = [0, 1].map(|which| match grabs.bind(which, &wanted[which]) {
                Ok(()) => set(&wanted[which]),
                Err(why) => State::Failed(why.to_string()),
            });
            shown.answer(wanted, states);
            Way::X11(grabs)
        };
        Ok(Self { shown, way })
    }
    /// For tests of an app: no shortcuts, and nobody is asked for one.
    pub fn pretend() -> Self {
        Self {
            shown: Shortcuts::default(),
            way: Way::Asked(channel().0),
        }
    }
    /// The person chose new keys. An error says why they can't have them, and nothing changed.
    pub fn choose(&mut self, which: usize, keys: &str) -> Result<()> {
        let other = 1 - which;
        match &self.way {
            Way::X11(grabs) => {
                grabs.bind(which, keys)?;
                let asked = self.shown.attempt(which, keys);
                let mut states = self.shown.rows().map(|row| row.state.clone());
                states[which] = set(keys);
                self.shown.answer(&asked, states);
            }
            Way::Asked(desktop) => {
                ensure!(
                    keys.is_empty() || self.shown.row(other).keys != keys,
                    used_here(other)
                );
                let _ = desktop.send(Ask::Set(self.shown.attempt(which, keys)));
            }
        }
        Ok(())
    }
    /// The person clicked Add.
    pub fn add(&self) {
        self.ask(Ask::Add(self.shown.keys()))
    }
    pub fn login(&self, what: Login) {
        self.ask(Ask::Login(what))
    }
    /// X11 has no config of ours.
    fn ask(&self, ask: Ask) {
        if let Way::Asked(desktop) = &self.way {
            let _ = desktop.send(ask);
        }
    }
}
fn set(keys: &str) -> State {
    if keys.is_empty() {
        State::NotSet
    } else {
        State::Set(keys.into())
    }
}

/// Everything that asks the desktop or touches its config, one at a time.
fn listen(tell: Tell, quirks: &'static Quirks) -> Sender<Ask> {
    let (tx, rx) = channel();
    thread::spawn(move || {
        let mut route = None;
        for ask in rx {
            let report = |asked: &Pair| Report {
                tell: tell.clone(),
                asked: asked.clone(),
            };
            match ask {
                Ask::Set(keys) => {
                    let to = report(&keys);
                    if route.is_none() && keys.iter().all(String::is_empty) {
                        to.states(Default::default())
                    } else {
                        route.get_or_insert_with(|| find(quirks)).set(&keys, to)
                    }
                }
                Ask::Add(keys) => route
                    .get_or_insert_with(|| find(quirks))
                    .add(&keys, report(&keys)),
                Ask::Login(what) => tell(Answer::Login(match what {
                    Login::Look => config::login(),
                    Login::Add => config::add_login(),
                    Login::Remove => config::remove_login(),
                })),
            }
        }
    });
    tx
}

/// Works everywhere: the person adds the line themselves.
struct ByHand;
impl Route for ByHand {
    fn set(&mut self, keys: &Pair, report: Report) {
        report.states(lines::by_hand(keys))
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    pub keys: String,
    pub state: State,
}
/// Keeps what was asked for last and not refused.
fn remember(last: &mut [Row; 2], keys: &Pair, states: &[State; 2]) {
    for (i, state) in states.iter().enumerate() {
        if !matches!(state, State::Failed(_) | State::Taken | State::Stays(_)) {
            last[i] = Row {
                keys: keys[i].clone(),
                state: state.clone(),
            }
        }
    }
}
/// What the settings show. New keys are only kept once the desktop takes them.
#[derive(Clone, Default)]
pub struct Shortcuts {
    kept: [Row; 2],
    tried: [Option<Row>; 2],
    /// A line the person added by hand, for a shortcut that is gone now.
    pub leftover: Option<Line>,
}
impl Shortcuts {
    pub fn new(keys: &Pair) -> Self {
        Self {
            kept: keys.clone().map(|keys| Row {
                state: if keys.is_empty() {
                    State::NotSet
                } else {
                    State::Waiting
                },
                keys,
            }),
            ..Self::default()
        }
    }
    pub fn row(&self, which: usize) -> &Row {
        self.tried[which].as_ref().unwrap_or(&self.kept[which])
    }
    pub fn rows(&self) -> [&Row; 2] {
        [self.row(0), self.row(1)]
    }
    /// The keys to save.
    pub fn keys(&self) -> Pair {
        self.kept.clone().map(|row| row.keys)
    }
    /// The keys that work as far as we know, for the places that only mention them.
    pub fn works(&self, which: usize) -> &str {
        match &self.kept[which] {
            Row {
                state: State::Set(name),
                ..
            } => name,
            Row {
                keys,
                state: State::ByHand(_) | State::Stays(_),
            } => keys,
            _ => "",
        }
    }
    /// Remembers what the person wants, and says what to ask the desktop for.
    pub fn attempt(&mut self, which: usize, keys: &str) -> Pair {
        self.settle();
        self.tried[which] = Some(Row {
            keys: keys.into(),
            state: State::Waiting,
        });
        self.rows().map(|row| row.keys.clone())
    }
    /// Which of them changed for good.
    pub fn answer(&mut self, asked: &Pair, states: [State; 2]) -> [bool; 2] {
        let mut changed = [false; 2];
        for (which, state) in states.into_iter().enumerate() {
            let keys = &asked[which];
            let kept = &mut self.kept[which];
            match &mut self.tried[which] {
                Some(row) if row.keys == *keys => {
                    if matches!(state, State::Waiting | State::Taken | State::Failed(_)) {
                        row.state = state;
                        continue;
                    }
                    if let State::Stays(_) = state {
                        // It still works, so its keys stay in sight and saved.
                        kept.state = state;
                        self.tried[which] = None;
                        continue;
                    }
                    if keys.is_empty()
                        && let State::ByHand(line) = &kept.state
                    {
                        self.leftover = Some(line.clone())
                    }
                    *kept = Row {
                        keys: keys.clone(),
                        state,
                    };
                    self.tried[which] = None;
                    changed[which] = true;
                }
                // An answer about keys the person has given up on says nothing.
                _ if kept.keys == *keys => kept.state = state,
                _ => {}
            }
        }
        changed
    }
    /// Forgets keys that were refused, and what was said about the last change.
    pub fn settle(&mut self) {
        self.leftover = None;
        for tried in &mut self.tried {
            tried.take_if(|row| row.state != State::Waiting);
        }
        for row in &mut self.kept {
            if let State::Stays(_) = row.state {
                row.state = State::Set(row.keys.clone())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        lines::{by_hand, line},
        *,
    };

    fn pair(a: &str, b: &str) -> Pair {
        [a, b].map(String::from)
    }
    fn set(keys: &str) -> State {
        State::Set(keys.into())
    }

    #[test]
    fn new_keys_are_kept_only_once_confirmed() {
        let mut s = Shortcuts::new(&pair("Ctrl+Alt+A", ""));
        s.answer(&pair("Ctrl+Alt+A", ""), [set("Ctrl+Alt+A"), State::NotSet]);
        let asked = s.attempt(0, "Super+K");
        assert_eq!(asked, pair("Super+K", ""));
        assert_eq!(s.row(0).state, State::Waiting);
        assert_eq!(s.keys(), pair("Ctrl+Alt+A", ""));
        assert_eq!(s.answer(&asked, [State::Taken, State::NotSet]), [false; 2]);
        assert_eq!(s.row(0).keys, "Super+K");
        assert_eq!(s.works(0), "Ctrl+Alt+A");
        s.settle();
        assert_eq!(s.row(0).state, set("Ctrl+Alt+A"));
        let asked = s.attempt(0, "Super+J");
        assert_eq!(asked, pair("Super+J", ""));
        assert_eq!(
            s.answer(&asked, [set("Meta+J"), State::NotSet]),
            [true, false]
        );
        assert_eq!((s.keys(), s.works(0)), (pair("Super+J", ""), "Meta+J"));
    }
    #[test]
    fn a_late_answer_does_not_confirm_other_keys() {
        let mut s = Shortcuts::default();
        let first = s.attempt(0, "Super+K");
        let second = s.attempt(0, "Super+J");
        s.answer(&first, [set("Super+K"), State::NotSet]);
        assert_eq!(s.row(0).state, State::Waiting);
        assert_eq!(s.keys(), pair("", ""));
        s.answer(&second, [set("Super+J"), State::NotSet]);
        assert_eq!(s.keys(), pair("Super+J", ""));
    }
    #[test]
    fn a_shortcut_that_could_not_be_cleared_keeps_its_keys() {
        let mut s = Shortcuts::new(&pair("Super+K", ""));
        s.answer(&pair("Super+K", ""), [set("Super+K"), State::NotSet]);
        let asked = s.attempt(0, "");
        let stays = State::Stays(line(Desktop::Sway, 0, "Super+K"));
        assert_eq!(s.answer(&asked, [stays.clone(), State::NotSet]), [false; 2]);
        assert_eq!(
            (s.row(0).keys.as_str(), &s.row(0).state),
            ("Super+K", &stays)
        );
        assert_eq!((s.keys(), s.works(0)), (pair("Super+K", ""), "Super+K"));
        s.settle();
        assert_eq!(s.row(0).state, set("Super+K"));
    }
    #[test]
    fn a_line_added_by_hand_is_remembered_when_its_shortcut_goes() {
        let mut s = Shortcuts::default();
        let asked = s.attempt(1, "Super+K");
        s.answer(&asked, by_hand(&asked));
        assert_eq!(s.works(1), "Super+K");
        let asked = s.attempt(1, "");
        s.answer(&asked, by_hand(&asked));
        assert_eq!((s.keys(), &s.row(1).state), (pair("", ""), &State::NotSet));
        assert!(s.leftover.is_some());
        s.settle();
        assert!(s.leftover.is_none());
    }
}
