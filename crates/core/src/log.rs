//! What happened, for finding out what went wrong. Off unless the person asks for it.
//! `--log` prints diagnostics. `--log-words` writes a local text log including the conversation.
use std::{
    fs::{DirBuilder, File, OpenOptions},
    io::Write,
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::PathBuf,
    sync::{Mutex, OnceLock},
    time::{Instant, SystemTime, UNIX_EPOCH},
};

struct Log {
    words: bool,
    start: Instant,
    lines: Option<Mutex<File>>,
}
fn log() -> Option<&'static Log> {
    static LOG: OnceLock<Option<Log>> = OnceLock::new();
    LOG.get_or_init(|| {
        let has = |flag: &str| std::env::args_os().skip(1).any(|a| a == flag);
        let words = has("--log-words");
        (words || has("--log")).then(|| {
            let mut lines = words.then(open).flatten().map(Mutex::new);
            // Every line counts from here.
            if let Some(file) = lines.as_mut().and_then(|f| f.get_mut().ok())
                && let Ok(now) = SystemTime::now().duration_since(UNIX_EPOCH)
            {
                let _ = writeln!(file, "0.0 the log begins at @{}", now.as_secs());
            }
            Log {
                words,
                start: Instant::now(),
                lines,
            }
        })
    })
    .as_ref()
}
fn open() -> Option<File> {
    let state = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".local/state")))?;
    let dir = state.join("othersky/log");
    DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&dir)
        .ok()?;
    OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .mode(0o600)
        .open(dir.join("log.txt"))
        .ok()
}

pub fn on() -> bool {
    log().is_some()
}
/// Numbers and fixed words only.
pub fn line(what: impl FnOnce() -> String) {
    let Some(log) = log() else { return };
    let what = what();
    match &log.lines {
        Some(file) => {
            if let Ok(mut file) = file.lock() {
                let _ = writeln!(file, "{:.1} {what}", log.start.elapsed().as_secs_f32());
            }
        }
        None => {
            let _ = writeln!(std::io::stderr(), "{what}");
        }
    }
}

/// Something that was said, seen or typed. Kept only with `--log-words`.
pub fn words(what: impl FnOnce() -> String) {
    if log().is_some_and(|l| l.words) {
        line(what)
    }
}
