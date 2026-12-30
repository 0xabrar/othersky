//! What a desktop knows othersky by.
use std::{
    env,
    path::{Path, PathBuf},
    sync::LazyLock,
};

/// GNOME only gives shortcuts to an app whose id has dots and is the name of its launcher.
pub const APP_ID: &str = "org.othersky.Othersky";
/// Where this program is. Read it before an update replaces the file, or Linux calls it deleted.
pub fn exe() -> &'static Path {
    static EXE: LazyLock<PathBuf> =
        LazyLock::new(|| env::current_exe().unwrap_or_else(|_| "othersky".into()));
    &EXE
}
