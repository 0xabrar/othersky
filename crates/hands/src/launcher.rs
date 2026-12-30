use super::*;

/// Desktops without a launcher message have a program for it. Those with a window of their own come
/// first, because keys are checked against the window that has the focus.
pub(crate) fn launcher(wayland: bool) -> Result<()> {
    let wayland: &[&[&str]] = if wayland {
        &[
            &["fuzzel"],
            &["wofi", "--show", "drun"],
            &["rofi", "-show", "drun"],
            &["dms", "ipc", "call", "spotlight", "toggle"],
        ]
    } else {
        &[]
    };
    for command in wayland.iter().copied().chain([
        &["xfce4-appfinder"][..],
        &["krunner"],
        &["ulauncher-toggle"],
        &["mate-panel", "--run-dialog"],
        &["rofi", "-show", "drun"],
    ]) {
        let found = std::env::var_os("PATH").is_some_and(|paths| {
            std::env::split_paths(&paths).any(|p| p.join(command[0]).is_file())
        });
        if !found {
            continue;
        }
        // It forks and returns at once, and the launcher outlives us.
        let started = std::process::Command::new("setsid")
            .env_remove("RUNE_UNIX_BACKEND")
            .arg("--fork")
            .args(command)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()?;
        if started.success() {
            return Ok(());
        }
    }
    bail!("No launcher found")
}
