//! Only edit the exact text we inspected. Files stay in the same directory
//! during replacement, including when the config itself is a symlink.
use super::{File, Format, path::can_write};
use anyhow::{Context, Result, ensure};
use std::{
    fs,
    io::Write,
    os::unix::fs::{MetadataExt, chown},
    path::Path,
    process::Command,
};
use tempfile::NamedTempFile;

fn replace(path: &Path, before: Option<&str>, after: Option<&str>) -> Result<()> {
    if before == after {
        return Ok(());
    }
    let dir = path.parent().context("No config directory")?;
    let mut tmp = NamedTempFile::new_in(dir)?;
    if let Some(text) = after {
        tmp.write_all(text.as_bytes())?;
        tmp.as_file().sync_all()?;
    }
    if let Some(old) = before {
        let meta = path.symlink_metadata()?;
        ensure!(
            meta.is_file() && can_write(path) && fs::read_to_string(path)? == old,
            "Config changed"
        );
        if after.is_some() {
            if tmp.as_file().metadata()?.gid() != meta.gid() {
                chown(tmp.path(), None, Some(meta.gid()))?
            }
            tmp.as_file().set_permissions(meta.permissions())?;
            tmp.persist(path)?;
        } else {
            fs::remove_file(path)?
        }
    } else if after.is_some() {
        tmp.persist_noclobber(path)?;
    }
    Ok(())
}

impl File {
    pub fn validate(&self) -> Result<()> {
        let (exe, args) = match self.format {
            Format::Niri | Format::Legacy => ("niri", ["validate", "-c"]),
            Format::Sway => ("sway", ["--validate", "-c"]),
            Format::Lua | Format::Hypr => ("Hyprland", ["--verify-config", "-c"]),
        };
        let out = Command::new(exe).args(args).arg(&self.source).output()?;
        ensure!(out.status.success(), "Config validation failed");
        Ok(())
    }

    fn reload(&self) -> Result<()> {
        match self.format {
            Format::Niri | Format::Legacy => {
                // It watches the file by itself. This is only faster, and new in 25.08.
                let _ = Command::new("niri")
                    .args(["msg", "action", "load-config-file"])
                    .output();
            }
            Format::Sway => {
                let out = Command::new("swaymsg").args(["-r", "reload"]).output()?;
                let v: serde_json::Value = serde_json::from_slice(&out.stdout)?;
                ensure!(
                    out.status.success() && v[0]["success"] == true,
                    "Cannot reload Sway"
                );
            }
            // Hyprland reads the startup command at the next login.
            Format::Lua | Format::Hypr => {}
        }
        Ok(())
    }

    pub fn apply(
        &self,
        main: &str,
        next: &str,
        old: Option<&str>,
        new: Option<&str>,
    ) -> Result<()> {
        if main == next && old == new {
            return Ok(());
        }
        self.validate()?;
        let mut attempted_reload = false;
        let result = self.transaction(main, next, old, new, || {
            self.validate()?;
            attempted_reload = true;
            self.reload()
        });
        if result.is_err() && attempted_reload {
            // A compositor can have applied a reload even when its reply was lost.
            let _ = self.reload();
        }
        result
    }

    pub(super) fn transaction(
        &self,
        main: &str,
        next: &str,
        old: Option<&str>,
        new: Option<&str>,
        check: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        ensure!(
            self.source.canonicalize()? == self.path && fs::read_to_string(&self.path)? == main,
            "Config changed"
        );
        if main != next {
            let backup = self.path.with_added_extension("othersky.bak");
            if !backup.try_exists()? {
                replace(&backup, None, Some(main))?;
            }
        }
        // Install a new include before its first reference, and remove the
        // last reference before deleting its target.
        if new.is_some() {
            replace(&self.extra, old, new)?
        }
        if let Err(error) = replace(&self.path, Some(main), Some(next)) {
            if new.is_some() {
                replace(&self.extra, new, old)?
            }
            return Err(error);
        }
        if let Err(error) = check() {
            replace(&self.path, Some(next), Some(main))?;
            if new.is_some() {
                replace(&self.extra, new, old)?
            }
            return Err(error);
        }
        if new.is_none() && old.is_some() {
            if let Err(error) = replace(&self.extra, old, None) {
                replace(&self.path, Some(next), Some(main))?;
                return Err(error);
            }
        }
        Ok(())
    }
}
