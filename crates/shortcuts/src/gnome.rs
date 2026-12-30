//! Custom shortcuts in GNOME's own keyboard settings, for a GNOME whose portal has no shortcuts,
//! such as 46. The list belongs to the person. Only the two entries at our own paths are ours.
use super::{
    COMMANDS, Line, Pair, Report, Route, Row, State,
    chord::parse_shortcut,
    config::ours,
    lines::{self, keysym, written},
    portal::ACTIONS,
    remember,
};
use othersky_core::Desktop;
use std::process::Command;

const KEYS: &str = "org.gnome.settings-daemon.plugins.media-keys";
const LIST: &str = "custom-keybindings";
/// Each entry of the list is a path, and has this schema there.
const CUSTOM: &str = "org.gnome.settings-daemon.plugins.media-keys.custom-keybinding";
const FOLDER: &str = "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/";

fn gsettings(args: &[&str]) -> Option<String> {
    let out = Command::new("gsettings").args(args).output().ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

pub(crate) fn matches(combo: &str, mask: u16, key: &str) -> bool {
    let mut bits = 0;
    for token in combo.split(['<', '>']) {
        match token.to_ascii_lowercase().as_str() {
            "primary" | "control" | "ctrl" => bits |= 4,
            "alt" | "mod1" => bits |= 8,
            "shift" => bits |= 1,
            "super" | "mod4" => bits |= 64,
            "" => (),
            _ => return bits == mask && token.eq_ignore_ascii_case(key),
        }
    }
    false
}
/// Whether GNOME itself has these keys. The person's custom shortcuts aren't in here.
pub(crate) fn taken(mask: u16, key: &str) -> bool {
    built_in(&gsettings, mask, key)
}
fn built_in(run: &dyn Fn(&[&str]) -> Option<String>, mask: u16, key: &str) -> bool {
    let name = keysym(key);
    [
        "org.gnome.desktop.wm.keybindings",
        "org.gnome.shell.keybindings",
        "org.gnome.mutter.keybindings",
        KEYS,
    ]
    .iter()
    .any(|schema| {
        run(&["list-recursively", schema]).is_some_and(|out| {
            out.split('\'')
                .skip(1)
                .step_by(2)
                .any(|s| matches(s, mask, &name))
        })
    })
}

/// Our keys as GNOME writes them.
fn accelerator(keys: &str) -> String {
    let (mods, key) = keys.rsplit_once('+').unwrap_or(("", keys));
    let mods = mods.split('+').filter(|m| !m.is_empty());
    let mods = mods.map(|m| format!("<{}>", if m == "Ctrl" { "Control" } else { m }));
    mods.collect::<String>() + &keysym(key)
}

/// A string as `gsettings` takes it.
fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\\', r"\\").replace('\'', r"\'"))
}
/// The string that `gsettings` printed.
fn value(printed: &str) -> Option<String> {
    let printed = printed.trim();
    let quote = printed.chars().next().filter(|c| "'\"".contains(*c))?;
    let mut rest = printed.strip_prefix(quote)?.strip_suffix(quote)?.chars();
    let mut text = String::new();
    while let Some(c) = rest.next() {
        text.push(if c == '\\' { rest.next()? } else { c })
    }
    Some(text)
}
/// The entries of a list, each exactly as it was printed. None for anything we don't understand,
/// because such a list is not ours to write.
fn items(list: &str) -> Option<Vec<&str>> {
    let list = list.trim();
    let list = list.strip_prefix("@as ").unwrap_or(list);
    let mut rest = list.strip_prefix('[')?.strip_suffix(']')?.trim();
    let mut items = vec![];
    while !rest.is_empty() {
        let quote = rest.chars().next().filter(|c| "'\"".contains(*c))?;
        let mut escaped = false;
        let (end, _) = rest.char_indices().skip(1).find(|(_, c)| {
            let ends = *c == quote && !escaped;
            escaped = *c == '\\' && !escaped;
            ends
        })?;
        items.push(&rest[..=end]);
        rest = rest[end + 1..].trim_start();
        if !rest.is_empty() {
            rest = rest.strip_prefix(',')?.trim_start()
        }
    }
    Some(items)
}

fn path(which: usize) -> String {
    format!("{FOLDER}othersky-{}/", COMMANDS[which])
}
/// Which of ours an entry of the list is, by its path alone.
fn which(item: &str) -> Option<usize> {
    let at = value(item)?;
    [0, 1].into_iter().find(|&i| path(i) == at)
}
#[derive(Clone, Debug, PartialEq)]
struct Entry {
    binding: String,
    command: String,
}
impl Entry {
    fn has(&self, keys: &str) -> bool {
        parse_shortcut(keys).is_ok_and(|(mask, key)| matches(&self.binding, mask, &keysym(key)))
    }
    /// Which of our two commands it runs, if it runs one.
    fn runs(&self) -> Option<usize> {
        ours(&shlex::split(&self.command)?)
    }
}

pub(crate) struct Gnome {
    run: Box<dyn Fn(&[&str]) -> Option<String>>,
    /// What was last asked for and not refused.
    last: [Row; 2],
}
/// None where GNOME has no such settings.
pub(crate) fn open() -> Option<Gnome> {
    let gnome = Gnome {
        run: Box::new(gsettings),
        last: Default::default(),
    };
    gnome.read().is_some().then_some(gnome)
}
impl Gnome {
    /// Whether the person has added one of ours, now or before an update of GNOME.
    pub fn in_use(&self) -> bool {
        self.read()
            .is_some_and(|(ours, _)| ours.iter().any(Option::is_some))
    }
    fn list(&self) -> Option<String> {
        let list = (self.run)(&["get", KEYS, LIST])?;
        items(&list).is_some().then_some(list)
    }
    fn entry(&self, path: &str) -> Option<Entry> {
        let schema = format!("{CUSTOM}:{path}");
        let get = |key| value(&(self.run)(&["get", &schema, key])?);
        Some(Entry {
            binding: get("binding")?,
            command: get("command")?,
        })
    }
    /// Ours, and everybody else's.
    fn read(&self) -> Option<([Option<Entry>; 2], Vec<Entry>)> {
        let list = self.list()?;
        let mut own = [None, None];
        let mut theirs = vec![];
        for item in items(&list)? {
            let entry = value(item).and_then(|path| self.entry(&path));
            match which(item) {
                Some(i) => own[i] = entry,
                None => theirs.extend(entry),
            }
        }
        Some((own, theirs))
    }
    /// Lists ours as said, and leaves every other entry as it is and where it is.
    fn write_list(&self, listed: [bool; 2]) -> Option<()> {
        let now = self.list()?;
        let now = items(&now)?;
        let mut next: Vec<_> = now.iter().map(|item| item.to_string()).collect();
        next.retain(|item| which(item).is_none_or(|i| listed[i]));
        for i in [0, 1] {
            if listed[i] && !next.iter().any(|item| which(item) == Some(i)) {
                next.push(quoted(&path(i)))
            }
        }
        if next == now {
            return Some(());
        }
        if next.is_empty() {
            // Nobody who never had a custom shortcut has a list at all.
            (self.run)(&["reset", KEYS, LIST])?;
            if items(&self.list()?)?.is_empty() {
                return Some(());
            }
        }
        let list = match next.is_empty() {
            true => "@as []".into(),
            false => format!("[{}]", next.join(", ")),
        };
        (self.run)(&["set", KEYS, LIST, &list]).map(drop)
    }
    /// Makes the changed ones of ours what `next` says. GNOME reads an entry when it comes into the
    /// list, and can't give one the keys that another still has. So all that change leave the list
    /// first, and come back complete.
    fn write(&self, next: &[Option<Entry>; 2], changed: [bool; 2]) -> Option<()> {
        self.write_list([0, 1].map(|i| next[i].is_some() && !changed[i]))?;
        for i in [0, 1].into_iter().filter(|&i| changed[i]) {
            let schema = format!("{CUSTOM}:{}", path(i));
            let Some(entry) = &next[i] else {
                (self.run)(&["reset-recursively", &schema])?;
                continue;
            };
            for (key, text) in [
                ("name", ACTIONS[i].1),
                ("command", entry.command.as_str()),
                ("binding", entry.binding.as_str()),
            ] {
                (self.run)(&["set", &schema, key, &quoted(text)])?;
            }
        }
        self.write_list([0, 1].map(|i| next[i].is_some()))?;
        (self.read()?.0 == *next).then_some(())
    }

    fn states(&mut self, keys: &Pair, add: bool) -> [State; 2] {
        let states = self.ask(keys, add);
        remember(&mut self.last, keys, &states);
        states
    }
    fn ask(&self, keys: &Pair, add: bool) -> [State; 2] {
        let by_hand = |i: usize| State::ByHand(lines::line(Desktop::Gnome, i, &keys[i]));
        let Some((own, theirs)) = self.read() else {
            return [0, 1].map(|i| match (&self.last[i].state, keys[i].is_empty()) {
                (State::Set(_), true) => State::Stays(line(command(i))),
                (_, true) => State::NotSet,
                _ => by_hand(i),
            });
        };
        let writable = (self.run)(&["writable", KEYS, LIST]).is_some_and(|s| s.trim() == "true");
        let mut next = own.clone();
        let mut states = [0, 1].map(|i| {
            let k = &keys[i];
            if k.is_empty() {
                next[i] = None;
                let last = &self.last[i].keys;
                let stays = theirs.iter().find(|e| e.runs() == Some(i) && e.has(last));
                return stays.map_or(State::NotSet, |e| State::Stays(line(e.command.clone())));
            }
            if own[i].as_ref().is_some_and(|e| e.has(k)) {
                return State::Set(k.clone());
            }
            if keys[1 - i] == *k {
                return State::Taken;
            }
            if let Some(entry) = theirs.iter().find(|e| e.has(k)) {
                // The person may have added this very one themselves.
                if entry.runs() != Some(i) {
                    return State::Taken;
                }
                next[i] = None;
                return State::Set(k.clone());
            }
            let Ok((mask, key)) = parse_shortcut(k) else {
                return State::Failed("Try different keys.".into());
            };
            if built_in(&self.run, mask, key) {
                return State::Taken;
            }
            if !writable {
                return by_hand(i);
            }
            if !add {
                return State::Addable(line(command(i)));
            }
            next[i] = Some(Entry {
                binding: accelerator(k),
                command: command(i),
            });
            State::Set(k.clone())
        });
        let changed = [0, 1].map(|i| next[i] != own[i]);
        if changed != [false; 2] && self.write(&next, changed).is_none() {
            let _ = self.write(&own, changed);
            for i in [0, 1].into_iter().filter(|&i| changed[i]) {
                states[i] = if keys[i].is_empty() {
                    State::Stays(line(command(i)))
                } else {
                    State::Failed("Couldn’t change GNOME’s settings.".into())
                }
            }
        }
        states
    }
}
impl Route for Gnome {
    fn set(&mut self, keys: &Pair, report: Report) {
        report.states(self.states(keys, false))
    }
    fn add(&mut self, keys: &Pair, report: Report) {
        report.states(self.states(keys, true))
    }
}
fn command(which: usize) -> String {
    written("", false, which, "", &lines::command())
}
fn line(text: String) -> Line {
    Line {
        text,
        desktop: "GNOME",
        file: None,
        in_settings: true,
    }
}

#[cfg(test)]
mod tests;
