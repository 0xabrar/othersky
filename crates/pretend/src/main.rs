mod everyday;
mod wayland;

use anyhow::{Context, Result, bail, ensure};
use othersky_pretend::{Fault, SCENES, Server, Settings, scene, window::Windows};
use std::{env, time::Duration};
use tokio::time::{interval, timeout};

#[tokio::main(worker_threads = 2)]
async fn main() -> Result<()> {
    let mut args = env::args().skip(1);
    let choice = args.next().unwrap_or_else(|| "listen".into());
    if choice == "live" {
        ensure!(
            args.all(|arg| arg == "--wayland"),
            "usage: othersky-pretend live [--wayland]"
        );
        return othersky_pretend::live().await;
    }
    if choice == "list" {
        println!("{}", SCENES.join(" "));
        return Ok(());
    }
    let names = if choice == "all" {
        SCENES.to_vec()
    } else {
        vec![choice.as_str()]
    };
    let mut settings = Settings::default();
    let mut windows = None;
    let mut desktop = false;
    let mut wayland = false;
    for arg in args {
        match arg.as_str() {
            "--wayland" => wayland = true,
            "--desktop" => {
                desktop = true;
                windows = Some(Windows::desktop(&env::var("DISPLAY")?)?);
            }
            "--windows" => windows = Some(Windows::open(&env::var("DISPLAY")?)?),
            "--short-login" => settings.short_login = true,
            _ => {
                let (endpoint, mode) = arg.split_once('=').context("Expected endpoint=fault")?;
                ensure!(
                    matches!(
                        endpoint,
                        "browser" | "exchange" | "refresh" | "offer" | "planner"
                    ),
                    "Unknown endpoint"
                );
                settings.faults.insert(
                    endpoint.into(),
                    match mode {
                        "used" => Fault::Used,
                        "expired" => Fault::Expired,
                        "refuse" => Fault::Refuse,
                        "slow" => Fault::Slow(Duration::from_secs(25)),
                        "gone" => Fault::Gone,
                        _ => bail!("Unknown fault"),
                    },
                );
            }
        }
    }
    let mut sessions = vec![];
    for name in &names {
        let seconds = if wayland {
            150
        } else if desktop && *name == "profile" {
            160
        } else if matches!(*name, "yes" | "no" | "silence" | "question" | "planner") {
            75
        } else {
            20
        };
        sessions.push((
            (if wayland && *name == "everyday" {
                Some(everyday::read(&env::var("OTHERSKY_SCENE")?)?)
            } else if wayland {
                wayland::script(name)
            } else if desktop {
                othersky_pretend::desktop(name)
            } else {
                scene(name)
            })
            .context("Unknown scene. Use list.")?,
            Duration::from_secs(seconds),
        ));
    }
    let mut server = Server::start(settings, sessions).await?;
    println!("OTHERSKY_PRETEND={}", server.base);
    let mut passed = true;
    let mut poll = interval(Duration::from_millis(8));
    for name in names {
        println!("Start a session for {name}");
        if desktop && name == "profile" {
            // The first minute measures the app while off, before any session.
            ensure!(std::io::stdin().read_line(&mut String::new())? > 0);
        }
        let mut report = timeout(Duration::from_secs(180), async {
            loop {
                tokio::select! {
                r=server.reports.recv()=>return r.context("Server stopped"),
                _=poll.tick(),if windows.is_some()=>windows.as_mut().unwrap().poll()?,
                }
            }
        })
        .await
        .context("No completed session")??;
        if let Some(w) = &mut windows {
            w.poll()?;
            w.input.check(name, &mut report);
            println!(
                "Window received {} button events, {} keys, {} terminal events",
                w.input.buttons.len(),
                w.input.keys,
                w.input.terminal
            );
            w.reset()?;
        }
        println!("{report}");
        passed &= report.matched();
    }
    ensure!(passed, "Session checks failed");
    Ok(())
}
