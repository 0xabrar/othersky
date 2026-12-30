//! A key held for Skydive stays down in X11 even when this process is killed. So a second copy of
//! the program waits beside it, and lets go of everything the moment the first one is gone.
use anyhow::{Context, Result};
use std::{
    env,
    fs::File,
    io::{Read, Write},
    process::{ChildStdin, Command, Stdio},
};

const FLAG: &str = "--let-go-after";

/// The pipe closes when we end, however we end. Keep it for as long as the app runs.
pub struct Guard(#[allow(dead_code)] ChildStdin);
impl Guard {
    pub fn start() -> Result<Self> {
        // Its own session, so whatever kills the app's group does not take it along.
        let mut child = Command::new("setsid")
            .arg(env::current_exe()?)
            .arg(FLAG)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let mut pipe = child.stdin.take().context("No pipe")?;
        let mut ready = [0];
        child
            .stdout
            .take()
            .context("No acknowledgement")?
            .read_exact(&mut ready)?;
        anyhow::ensure!(ready == [1], "Guard unavailable");
        pipe.write_all(&[1])?;
        // It outlives us by design, so this only collects it when it ends early.
        std::thread::spawn(move || child.wait());
        Ok(Self(pipe))
    }
}

// Each guard holds the lock until its last X11 release is acknowledged. A new
// instance cannot begin using input while the previous guard is still cleaning up.
fn claim(lock: &File, ready: &mut impl Write) -> Result<()> {
    lock.lock()?;
    ready.write_all(&[1])?;
    ready.flush()?;
    Ok(())
}

/// Whether this copy was the one waiting. It never opens a window or reads a setting.
pub fn waited() -> Result<bool> {
    if env::args().nth(1).as_deref() != Some(FLAG) {
        return Ok(false);
    }
    let lock = File::options()
        .create(true)
        .append(true)
        .open(crate::Settings::config()?.join("input.lock"))?;
    claim(&lock, &mut std::io::stdout())?;
    let mut pipe = std::io::stdin().lock();
    let mut arm = [0];
    if pipe.read(&mut arm)? != 1 || arm != [1] || pipe.read(&mut arm)? != 0 {
        return Ok(true);
    }
    let (conn, screen) = x11rb::connect(None)?;
    let root = x11rb::connection::Connection::setup(&conn).roots[screen].root;
    othersky_hands::release_leftovers(&conn, root)?;
    Ok(true)
}

#[cfg(test)]
#[test]
fn restart_cannot_pass_a_guard_still_cleaning_up() -> Result<()> {
    let path = env::temp_dir().join(format!("othersky-guard-{}", std::process::id()));
    let previous = std::fs::File::create_new(&path)?;
    let next = std::fs::File::open(&path)?;
    std::fs::remove_file(path)?;
    previous.lock()?;

    let (ready, receive) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || {
        let mut ack = Vec::new();
        claim(&next, &mut ack).unwrap();
        ready.send(ack).unwrap();
    });
    assert!(
        receive
            .recv_timeout(std::time::Duration::from_millis(50))
            .is_err()
    );
    drop(previous);
    assert_eq!(
        receive.recv_timeout(std::time::Duration::from_secs(2))?,
        [1]
    );
    worker.join().unwrap();
    Ok(())
}
