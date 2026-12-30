//! The desktop owns the original file. Keep our bindings in a separate
//! include, except on old Niri where only a marked block is possible.
mod path;
mod read;
mod write;
use super::{
    Line, Pair, Report, Route, Row, State,
    chord::valid_shortcut,
    hotkey,
    lines::{self, keysym, written},
    remember,
};
use anyhow::{Context, Result, ensure};
use othersky_core::Desktop;
use path::can_write;
use read::Scan;
pub(crate) use read::ours;
use std::{fs, path::PathBuf, process::Command};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Format {
    Sway,
    Niri,
    Legacy,
    Hypr,
    Lua,
}
struct File {
    home: PathBuf,
    source: PathBuf,
    path: PathBuf,
    extra: PathBuf,
    format: Format,
}
#[derive(Default, serde::Serialize, serde::Deserialize, PartialEq, Debug, Clone)]
struct Owned {
    keys: Pair,
    login: bool,
    command: String,
}
impl Owned {
    fn empty(&self) -> bool {
        !self.login && self.keys.iter().all(String::is_empty)
    }
}
struct Edit {
    main: String,
    base: String,
    extra: Option<String>,
    owned: Owned,
    scan: Scan,
}

const BEGIN: &str = "\n// BEGIN Othersky\n";
const END: &str = "// END Othersky\n";
fn quote(s: &str) -> String {
    serde_json::to_string(s).unwrap()
}
fn shell(s: &str) -> String {
    shlex::try_quote(s).unwrap().into_owned()
}

impl File {
    fn desktop(&self) -> &'static str {
        match self.format {
            Format::Niri | Format::Legacy => "Niri",
            Format::Sway => "Sway",
            _ => "Hyprland",
        }
    }
    fn startup(&self, cmd: &str) -> String {
        Self::startup_line(self.format, cmd)
    }
    fn startup_line(format: Format, cmd: &str) -> String {
        match format {
            Format::Niri | Format::Legacy => format!("spawn-at-startup {} \"--login\"", quote(cmd)),
            Format::Sway => format!("exec {} --login", shell(cmd)),
            Format::Hypr => format!("exec-once = {} --login", shell(cmd)),
            Format::Lua => format!(
                "hl.on(\"hyprland.start\", function() hl.exec_cmd({}) end)",
                quote(&format!("{} --login", shell(cmd)))
            ),
        }
    }
    fn link(&self) -> Result<String> {
        let name = self.extra.to_str().context("Bad config path")?;
        ensure!(
            !name.contains(['\n', '\r', '$', '\x60', '*', '?', '[', '#', ';', '%']),
            "Unsupported path"
        );
        Ok(format!(
            "\n{}\n",
            match self.format {
                Format::Niri => format!("include {}", quote(name)),
                Format::Sway => format!("include {}", shell(name)),
                Format::Lua => format!("dofile({})", quote(name)),
                Format::Hypr => format!("source = {name}"),
                Format::Legacy => unreachable!(),
            }
        ))
    }
    fn body(&self, owned: &Owned) -> Result<String> {
        let comment = match self.format {
            Format::Sway | Format::Hypr => "#",
            Format::Lua => "--",
            _ => "//",
        };
        let mut body = format!("{comment} Othersky {}\n", serde_json::to_string(owned)?);
        let binds = self.format == Format::Niri && owned.keys.iter().any(|k| !k.is_empty());
        if binds {
            body.push_str("binds {\n")
        }
        for (i, key) in owned.keys.iter().enumerate() {
            if !key.is_empty() {
                ensure!(
                    matches!(self.format, Format::Niri | Format::Legacy | Format::Sway)
                        && valid_shortcut(key),
                    "Bad shortcut"
                );
                if binds || self.format == Format::Legacy {
                    body.push_str("    ")
                }
                body.push_str(&written(self.desktop(), false, i, key, &owned.command));
                body.push('\n')
            }
        }
        if binds {
            body.push_str("}\n")
        }
        if owned.login && self.format != Format::Legacy {
            body.push_str(&self.startup(&owned.command));
            body.push('\n')
        }
        Ok(body)
    }
    fn parse(&self, body: &str) -> Result<Owned> {
        let data = body
            .lines()
            .next()
            .and_then(|s| s.split_once(" Othersky "))
            .context("Unknown config file")?
            .1;
        let owned: Owned = serde_json::from_str(data)?;
        ensure!(body == self.body(&owned)?, "Our file changed");
        Ok(owned)
    }
    fn inspect(&self) -> Result<Edit> {
        let main = fs::read_to_string(&self.path)?;
        let mut base = main.clone();
        let mut extra = None;
        let mut owned = Owned::default();
        if self.format == Format::Legacy {
            if let Some((before, tail)) = main.split_once(BEGIN) {
                let (body, after) = tail.split_once(END).context("Broken markers")?;
                owned = self.parse(body)?;
                base = format!("{before}{after}");
                if owned.login {
                    let line = format!("\n{}\n", self.startup(&owned.command));
                    ensure!(base.matches(&line).count() == 1, "Startup line changed");
                    base = base.replacen(&line, "", 1);
                }
                if let Some(s) = base.strip_suffix("\n// Othersky binds\nbinds {}\n") {
                    base = s.to_owned()
                }
            }
            ensure!(
                !base.contains(BEGIN) && !base.contains(END),
                "Broken markers"
            );
        } else {
            let link = self.link()?;
            let count = main.matches(&link).count();
            ensure!(count <= 1, "Duplicate include");
            if count == 1 {
                ensure!(self.extra.symlink_metadata()?.is_file(), "Unsafe include");
                let body = fs::read_to_string(&self.extra)?;
                owned = self.parse(&body)?;
                extra = Some(body);
                base = main.replacen(&link, "", 1);
            } else {
                ensure!(
                    self.extra.symlink_metadata().is_err(),
                    "File already exists"
                )
            }
        }
        let mut scan = Scan::default();
        scan.read(self, &self.source, &base)?;
        Ok(Edit {
            main,
            base,
            extra,
            owned,
            scan,
        })
    }
    fn allowed(&self) -> bool {
        can_write(&self.path)
            && can_write(self.path.parent().unwrap())
            && (!self.extra.exists() || can_write(&self.extra))
    }
    fn render(&self, e: &Edit, new: &Owned) -> Result<(String, Option<String>)> {
        if new.empty() {
            return Ok((e.base.clone(), None));
        }
        let body = self.body(new)?;
        if self.format != Format::Legacy {
            let main = if e.extra.is_some() {
                e.main.clone()
            } else {
                format!("{}{}", e.main, self.link()?)
            };
            return Ok((main, Some(body)));
        }
        let mut main = e.base.clone();
        let pos = e.scan.binds.unwrap_or_else(|| {
            main.push_str("\n// Othersky binds\nbinds {}\n");
            main.len() - 2
        });
        main.insert_str(pos, &format!("{BEGIN}{body}{END}"));
        if new.login {
            main.push_str(&format!("\n{}\n", self.startup(&new.command)))
        }
        Ok((main, None))
    }
    fn save(&self, e: &Edit, new: &Owned) -> Result<()> {
        let (main, extra) = self.render(e, new)?;
        self.apply(&e.main, &main, e.extra.as_deref(), extra.as_deref())
    }
    /// The file our own lines are in.
    fn holds(&self) -> &PathBuf {
        if self.format == Format::Legacy {
            &self.source
        } else {
            &self.extra
        }
    }
    /// The line that opens othersky at login, ours or one the person added.
    fn opens(&self) -> Option<Line> {
        for path in [&self.source, &self.extra] {
            let mut line = self.line(self.startup(&lines::command()));
            line.file = Some(path.clone());
            match fs::read_to_string(path) {
                Ok(text) => {
                    let found = text.lines().map(str::trim).find(|l| {
                        !["#", "//", "--"].iter().any(|c| l.starts_with(c))
                            && l.contains("othersky")
                            && l.contains("--login")
                    });
                    if let Some(found) = found {
                        line.text = found.into();
                        return Some(line);
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(_) => return Some(line),
            }
        }
        None
    }
    fn line(&self, text: String) -> Line {
        Line {
            text,
            desktop: self.desktop(),
            file: Some(self.source.clone()),
            in_settings: false,
        }
    }
}

fn normalized(name: &str) -> String {
    let (prefix, k) = name
        .rsplit_once('+')
        .map(|(p, k)| (format!("{p}+"), k))
        .unwrap_or((String::new(), name));
    format!("{prefix}{}", keysym(k))
}
struct Config {
    desktop: Desktop,
    /// What was last asked for and not refused.
    last: [Row; 2],
}
impl Config {
    fn states(&mut self, keys: &Pair, add: bool) -> [State; 2] {
        let states = match File::discover(self.desktop) {
            Ok(file) => self.ask(&file, keys, add),
            Err(_) => self.unread(None, keys),
        };
        remember(&mut self.last, keys, &states);
        states
    }
    /// The answer where the config can't be read. Keys that worked until now still do.
    fn unread(&self, file: Option<&File>, keys: &Pair) -> [State; 2] {
        [0, 1].map(|i| {
            let last = &self.last[i];
            let stays = keys[i].is_empty() && matches!(last.state, State::Set(_));
            let key = if stays { &last.keys } else { &keys[i] };
            if key.is_empty() {
                return State::NotSet;
            }
            let mut line = lines::line(self.desktop, i, key);
            if let Some(file) = file {
                line.file = Some(if stays { file.holds() } else { &file.source }.clone())
            }
            if stays {
                State::Stays(line)
            } else {
                State::ByHand(line)
            }
        })
    }
    fn ask(&self, file: &File, keys: &Pair, add: bool) -> [State; 2] {
        let Ok(e) = file.inspect() else {
            return self.unread(Some(file), keys);
        };
        let mut states = lines::by_hand(keys);
        for state in &mut states {
            if let State::ByHand(l) = state {
                l.file = Some(file.source.clone())
            }
        }
        let mut next = e.owned.clone();
        let mut changed = false;
        for (i, k) in keys.iter().enumerate() {
            let bound = |key: &str| e.scan.bound(&normalized(key));
            if k.is_empty() {
                let last = &self.last[i].keys;
                if last.is_empty() {
                    continue;
                }
                if let Some(theirs) = bound(last).filter(|b| b.ours == Some(i)) {
                    states[i] = State::Stays(Line {
                        text: theirs.text.clone(),
                        desktop: file.desktop(),
                        file: Some(theirs.file.clone()),
                        in_settings: false,
                    })
                }
                if !next.keys[i].is_empty() {
                    next.keys[i].clear();
                    changed = true;
                }
            } else if !valid_shortcut(k) || hotkey::trigger(k).is_none() {
                states[i] = State::Failed("Try different keys.".into());
            } else if k == &e.owned.keys[i] {
                if file.validate().is_ok() {
                    states[i] = State::Set(k.clone())
                }
            } else if keys[1 - i] == *k {
                states[i] = State::Taken;
            } else if let Some(theirs) = bound(k) {
                // The person may have added this very line themselves.
                if theirs.ours == Some(i) {
                    states[i] = State::Set(k.clone());
                    changed |= !next.keys[i].is_empty();
                    next.keys[i].clear();
                } else {
                    states[i] = State::Taken
                }
            } else if e.scan.in_mode(&normalized(k)) {
                continue;
            } else if add {
                next.keys[i] = k.clone();
                changed = true;
            } else if let State::ByHand(line) = &states[i]
                && file.allowed()
                && file.validate().is_ok()
            {
                states[i] = State::Addable(line.clone());
            }
        }
        if changed {
            next.command = lines::command();
            let ok = file.allowed() && file.save(&e, &next).is_ok();
            for (i, k) in keys.iter().enumerate() {
                let was = &e.owned.keys[i];
                if next.keys[i] == *was || matches!(states[i], State::Stays(_)) {
                    continue;
                }
                states[i] = match (ok, k.is_empty()) {
                    (true, true) => State::NotSet,
                    (true, false) => State::Set(k.clone()),
                    (false, true) => State::Stays(Line {
                        text: written(file.desktop(), false, i, was, &e.owned.command),
                        desktop: file.desktop(),
                        file: Some(file.holds().clone()),
                        in_settings: false,
                    }),
                    (false, false) => State::Failed("Couldn't update the config.".into()),
                }
            }
        }
        states
    }
}
impl Route for Config {
    fn set(&mut self, keys: &Pair, report: Report) {
        report.states(self.states(keys, false))
    }
    fn add(&mut self, keys: &Pair, report: Report) {
        report.states(self.states(keys, true))
    }
}
pub(super) fn hyprland_line(which: usize, keys: &str) -> Option<Line> {
    let file = File::discover(Desktop::Hyprland).ok()?;
    Some(file.line(lines::written(
        file.desktop(),
        file.format == Format::Lua,
        which,
        keys,
        &lines::command(),
    )))
}

pub fn open() -> Option<Box<dyn Route>> {
    let d = Desktop::current();
    matches!(d, Desktop::Sway | Desktop::Niri).then(|| {
        Box::new(Config {
            desktop: d,
            last: Default::default(),
        }) as Box<dyn Route>
    })
}

fn startup(change: Option<bool>) -> State {
    let desktop = Desktop::current();
    if !matches!(desktop, Desktop::Sway | Desktop::Niri | Desktop::Hyprland) {
        return State::NotSet;
    }
    if change != Some(false)
        && Command::new("systemctl")
            .args([
                "--user",
                "is-active",
                "--quiet",
                "xdg-desktop-autostart.target",
                "sway-xdg-autostart.target",
            ])
            .output()
            .is_ok_and(|o| o.status.success())
    {
        return State::NotSet;
    }
    let Ok(file) = File::discover(desktop) else {
        // We never wrote to a config like that.
        if change == Some(false) {
            return State::NotSet;
        }
        let mut line = lines::line(desktop, 0, "F1");
        let format = match desktop {
            Desktop::Sway => Format::Sway,
            Desktop::Niri => Format::Niri,
            _ if line.text.starts_with("hl.") => Format::Lua,
            _ => Format::Hypr,
        };
        line.text = File::startup_line(format, &lines::command());
        return State::ByHand(line);
    };
    if change == Some(false) {
        return forget_login(&file);
    }
    let cmd = lines::command();
    let line = file.line(file.startup(&cmd));
    let Ok(e) = file.inspect() else {
        return State::ByHand(line);
    };
    if e.scan.dex || file.opens().is_some() {
        return State::NotSet;
    }
    if change == Some(true) {
        let next = Owned {
            login: true,
            command: cmd,
            ..e.owned.clone()
        };
        if !file.allowed() || file.save(&e, &next).is_err() {
            return State::ByHand(line);
        }
        return State::NotSet;
    }
    if file.allowed() && file.validate().is_ok() {
        State::Addable(line)
    } else {
        State::ByHand(line)
    }
}
fn forget_login(file: &File) -> State {
    if let Ok(e) = file.inspect()
        && e.owned.login
        && file.allowed()
    {
        let next = Owned {
            login: false,
            command: lines::command(),
            ..e.owned.clone()
        };
        let _ = file.save(&e, &next);
    }
    file.opens().map_or(State::NotSet, State::Stays)
}
pub fn login() -> State {
    startup(None)
}
pub fn add_login() -> State {
    startup(Some(true))
}
pub fn remove_login() -> State {
    startup(Some(false))
}

#[cfg(test)]
mod tests;
