//! Inspect included files but never rewrite or format them.
use super::{File, Format};
use crate::COMMANDS;
use anyhow::{Context, Result, bail, ensure};
use knuffel::{ast::Literal, span::Span};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
};

/// What the person's own config does with some keys.
pub(super) struct Bound {
    /// Which of our two commands it runs, if it runs one.
    pub ours: Option<usize>,
    pub text: String,
    pub file: PathBuf,
}
#[derive(Default)]
pub(super) struct Scan {
    used: HashMap<String, Bound>,
    modes: HashSet<String>,
    pub dex: bool,
    pub binds: Option<usize>,
    vars: HashMap<String, String>,
    seen: HashSet<PathBuf>,
}

fn chord(key: &str) -> String {
    let key = key.to_ascii_lowercase();
    let mut parts = key.split('+').map(str::trim).collect::<Vec<_>>();
    let last = parts.pop().unwrap_or("");
    for m in &mut parts {
        *m = match *m {
            "control" => "ctrl",
            "mod4" | "win" | "logo" | "mod" => "super",
            "mod1" => "alt",
            m => m,
        };
    }
    parts.sort_unstable();
    parts.push(last);
    parts.join("+")
}

/// Which of our two shortcuts this command is, by name or by any path to it.
pub(crate) fn ours(words: &[String]) -> Option<usize> {
    let [program, option] = words else {
        return None;
    };
    if Path::new(program).file_name()? != "othersky" {
        return None;
    }
    let option = option.strip_prefix("--")?;
    COMMANDS.iter().position(|command| *command == option)
}

impl Scan {
    pub fn in_mode(&self, keys: &str) -> bool {
        self.modes.contains(&chord(keys))
    }
    pub fn bound(&self, keys: &str) -> Option<&Bound> {
        self.used.get(&chord(keys))
    }
    pub fn read(&mut self, file: &File, path: &Path, text: &str) -> Result<()> {
        ensure!(self.seen.len() < 64, "Too many includes");
        if !self.seen.insert(path.canonicalize()?) {
            return Ok(());
        }
        match file.format {
            Format::Niri | Format::Legacy => {
                let doc = knuffel::parse_ast::<Span>("config", text)
                    .map_err(|_| anyhow::anyhow!("Cannot read Niri config"))?;
                for node in doc.nodes {
                    match node.node_name.as_ref() {
                        "binds" => {
                            if path == file.source
                                && let Some(body) = &node.children
                            {
                                self.binds = Some(body.span().0 + 1);
                            }
                            for bind in node.children() {
                                let span = bind.span();
                                let run = bind.children().next().and_then(|action| {
                                    let words =
                                        action.arguments.iter().map(|a| match &*a.literal {
                                            Literal::String(s) => Some(s.to_string()),
                                            _ => None,
                                        });
                                    let words: Vec<_> = words.collect::<Option<_>>()?;
                                    match action.node_name.as_ref() {
                                        "spawn" => ours(&words),
                                        "spawn-sh" => ours(&shlex::split(words.first()?)?),
                                        _ => None,
                                    }
                                });
                                let bound = Bound {
                                    ours: run,
                                    text: text[span.0..span.1].trim().into(),
                                    file: path.into(),
                                };
                                self.used.insert(chord(&bind.node_name), bound);
                            }
                        }
                        "include" => {
                            let Some(Literal::String(target)) =
                                node.arguments.first().map(|a| &*a.literal)
                            else {
                                bail!("Unknown include")
                            };
                            let optional = node.properties.iter().any(|(k, v)| {
                                k.as_ref() == "optional"
                                    && matches!(*v.literal, Literal::Bool(true))
                            });
                            self.include(file, path, target, optional)?;
                        }
                        "spawn-at-startup" | "spawn-sh-at-startup" => {
                            self.dex |= node.arguments.iter().any(|a| matches!(&*a.literal, Literal::String(s) if s.split_whitespace().any(|w| w=="dex" || w.ends_with("/dex")))) &&
                                node.arguments.iter().any(|a| matches!(&*a.literal, Literal::String(s) if s.contains("--autostart") || s.contains("-a")));
                        }
                        _ => {}
                    }
                }
            }
            Format::Sway => {
                let mut in_mode = false;
                for line in text.replace("\\\n", "").lines() {
                    let line = line.trim();
                    if line.is_empty() || line.starts_with('#') {
                        continue;
                    }
                    let mut words = shlex::split(line).context("Cannot read Sway line")?;
                    for word in words
                        .iter_mut()
                        .skip(if line.starts_with("set ") { 2 } else { 1 })
                    {
                        for (var, value) in &self.vars {
                            *word = word.replace(var, value)
                        }
                    }
                    let Some(cmd) = words.first() else { continue };
                    match cmd.to_ascii_lowercase().as_str() {
                        "mode" if words.last().is_some_and(|w| w == "{") => in_mode = true,
                        "}" => in_mode = false,
                        "set" if words.len() >= 3 => {
                            self.vars.insert(words[1].clone(), words[2..].join(" "));
                        }
                        "include" => {
                            for name in &words[1..] {
                                self.include(file, path, name, false)?
                            }
                        }
                        "bindsym" => {
                            let at = words[1..]
                                .iter()
                                .position(|w| !w.starts_with("--"))
                                .context("Unknown bindsym")?;
                            let (key, run) = words[1 + at..].split_first().unwrap();
                            ensure!(
                                !key.contains('$') && key != "{",
                                "Cannot check Sway binding"
                            );
                            if in_mode {
                                self.modes.insert(chord(key));
                            } else {
                                let run = match run {
                                    [exec, rest @ ..] if exec == "exec" => ours(
                                        rest.strip_prefix(&["--no-startup-id".into()])
                                            .unwrap_or(rest),
                                    ),
                                    _ => None,
                                };
                                let bound = Bound {
                                    ours: run,
                                    text: line.into(),
                                    file: path.into(),
                                };
                                self.used.insert(chord(key), bound);
                            }
                        }
                        "bindcode" => bail!("Cannot check numeric Sway bindings"),
                        "exec" | "exec_always" => {
                            self.dex |= words.iter().any(|w| w == "dex" || w.ends_with("/dex"))
                                && words.iter().any(|w| w == "-a" || w == "--autostart")
                        }
                        _ => {}
                    }
                }
            }
            Format::Hypr | Format::Lua => {
                for line in text
                    .lines()
                    .map(str::trim)
                    .filter(|s| !s.starts_with('#') && !s.starts_with("--"))
                {
                    if let Some(("source", name)) =
                        line.split_once('=').map(|(a, b)| (a.trim(), b.trim()))
                    {
                        self.include(file, path, name, false)?;
                    }
                    if file.format == Format::Lua {
                        ensure!(
                            !["require", "dofile", "loadfile"]
                                .iter()
                                .any(|f| line.contains(f)),
                            "Lua config loads other files"
                        );
                    }
                    self.dex |= line.contains("dex ")
                        && (line.contains("--autostart") || line.contains(" -a"));
                }
            }
        }
        Ok(())
    }

    fn include(&mut self, file: &File, path: &Path, name: &str, optional: bool) -> Result<()> {
        let name = name
            .strip_prefix("~/")
            .or_else(|| name.strip_prefix("$HOME/"))
            .map(|n| file.home.join(n))
            .unwrap_or_else(|| path.parent().unwrap().join(name));
        let str_path = name.to_str().context("Unsupported include")?;
        ensure!(!str_path.contains(['$', '\x60']), "Dynamic config include");
        if matches!(file.format, Format::Sway | Format::Hypr) && str_path.contains(['*', '?', '['])
        {
            let folder = name.parent().context("Missing include directory")?;
            // An unmatched glob (including a distro's missing config.d)
            // expands to no files in Sway.
            if !folder.try_exists()? {
                return Ok(());
            }
            let parent = folder.canonicalize()?;
            let pattern = name.file_name().unwrap().to_str().unwrap();
            let pattern = glob::Pattern::new(pattern)?;
            if parent == file.path.parent().unwrap() {
                for generated in [&file.extra, &file.path.with_added_extension("othersky.bak")] {
                    ensure!(
                        !pattern.matches(&generated.file_name().unwrap().to_string_lossy()),
                        "Include would load generated files"
                    );
                }
            }
            let mut paths = fs::read_dir(parent)?.collect::<std::io::Result<Vec<_>>>()?;
            paths.sort_by_key(|entry| entry.file_name());
            for entry in paths {
                if pattern.matches(&entry.file_name().to_string_lossy()) {
                    self.child(file, &entry.path())?;
                }
            }
        } else if !(optional && !name.try_exists()?) {
            self.child(file, &name)?;
        }
        Ok(())
    }
    fn child(&mut self, file: &File, path: &Path) -> Result<()> {
        let real = path.canonicalize()?;
        ensure!(real.is_file(), "Expected a config file");
        ensure!(real != file.extra, "Unexpected Othersky include");
        self.read(file, path, &fs::read_to_string(&real)?)
    }
}
