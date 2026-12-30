use anyhow::{Context, Result, ensure};
use othersky_core::{Device, Devices};
use serde_json::Value;
use std::process::{Command, Stdio};
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    time::{Duration, sleep, timeout},
};

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Route {
    Mic,
    Monitor,
    Speaker,
}
struct Entry {
    index: Option<u64>,
    device: Device,
    echo: bool,
    monitor: Option<String>,
}

fn parse(bytes: &[u8]) -> Result<Vec<Entry>> {
    let list: Vec<Value> = serde_json::from_slice(bytes).context("Invalid audio device list")?;
    Ok(list
        .into_iter()
        .filter_map(|item| {
            let id = item["name"].as_str()?;
            if id.is_empty()
                || id.ends_with(".monitor")
                || item["properties"]["device.class"] == "monitor"
            {
                return None;
            }
            let name = item["description"]
                .as_str()
                .filter(|s| !s.is_empty())
                .unwrap_or(id);
            let echo = [id, name, item["driver"].as_str().unwrap_or_default()]
                .iter()
                .any(|value| {
                    let s = value.to_ascii_lowercase().replace(['-', '_', ' ', '.'], "");
                    s.contains("echocancel")
                });
            Some(Entry {
                index: item["index"].as_u64(),
                device: Device {
                    id: id.into(),
                    name: name.into(),
                },
                echo,
                monitor: item["monitor_source_name"]
                    .as_str()
                    .or_else(|| item["monitor_source"].as_str())
                    .map(String::from),
            })
        })
        .collect())
}

fn pactl(args: &[&str]) -> Command {
    let mut c = Command::new("pactl");
    c.args(args)
        .env_remove("RUNE_UNIX_BACKEND")
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stderr(Stdio::null());
    c
}
fn list(kind: &str) -> Result<Vec<Device>> {
    let result = pactl(&["-f", "json", "list", kind]).output()?;
    ensure!(result.status.success(), "Audio devices unavailable");
    Ok(parse(&result.stdout)?
        .into_iter()
        .map(|entry| entry.device)
        .collect())
}

/// Blocking. Keep available devices visible if either X11 or audio is down.
pub fn devices() -> Result<Devices> {
    let screens = crate::screen::screens();
    let microphones = list("sources");
    let speakers = list("sinks");
    ensure!(
        screens.is_ok() || microphones.is_ok() || speakers.is_ok(),
        "Devices unavailable"
    );
    Ok(Devices {
        screens: screens.unwrap_or_default(),
        microphones: microphones.unwrap_or_default(),
        speakers: speakers.unwrap_or_default(),
    })
}
/// Whether a microphone or a speaker came or went. Everything a program plays is reported too.
fn device_event(line: &str) -> bool {
    let device = line.contains(" on source #") || line.contains(" on sink #");
    device && (line.contains("'new'") || line.contains("'remove'"))
}
/// Calls `changed` each time the microphones and speakers may be others, for as long as it runs. So
/// it does when the sound server goes or comes back.
pub async fn watch_devices(changed: impl Fn()) {
    // How long nothing has to happen before we look, after a device came or went. A headset brings
    // several at once.
    const SETTLES: Duration = Duration::from_millis(300);
    loop {
        let mut command = tokio::process::Command::from(pactl(&["subscribe"]));
        let mut there = false;
        if let Ok(mut child) = command.stdout(Stdio::piped()).kill_on_drop(true).spawn()
            && let Some(out) = child.stdout.take()
        {
            let mut lines = BufReader::new(out).lines();
            // It ends at once if there is no server.
            let mut look = Some(Duration::from_secs(1));
            loop {
                let line = match look {
                    Some(soon) => match timeout(soon, lines.next_line()).await {
                        Ok(line) => line,
                        Err(_) => {
                            (look, there) = (None, true);
                            changed();
                            continue;
                        }
                    },
                    None => lines.next_line().await,
                };
                match line {
                    Ok(Some(line)) if device_event(&line) => look = Some(SETTLES),
                    Ok(Some(_)) => {}
                    _ => break,
                }
            }
        }
        if there {
            changed()
        }
        sleep(Duration::from_secs(5)).await;
    }
}
#[test]
fn only_devices_that_come_or_go_count() {
    assert!(device_event("Event 'new' on source #12"));
    assert!(device_event("Event 'remove' on sink #3"));
    for other in [
        "Event 'change' on source #12",
        "Event 'new' on source-output #7",
        "Event 'new' on sink-input #7",
        "Event 'remove' on client #40",
    ] {
        assert!(!device_event(other), "{other}");
    }
}
async fn query(args: &[&str]) -> Result<Vec<u8>> {
    let mut cmd = tokio::process::Command::from(pactl(args));
    let result = timeout(Duration::from_secs(2), cmd.kill_on_drop(true).output()).await??;
    ensure!(result.status.success(), "Audio server unavailable");
    Ok(result.stdout)
}

fn select(
    entries: &[Entry],
    route: Route,
    id: &str,
    default: &str,
) -> Option<(String, Option<u64>)> {
    let find = |name: &str| entries.iter().find(|e| e.device.id == name);
    let chosen = if route == Route::Mic && id.is_empty() {
        entries.iter().find(|e| e.echo)
    } else {
        None
    }
    .or_else(|| find(id))
    .or_else(|| find(default))
    .or_else(|| entries.first())?;
    let name = if route == Route::Monitor {
        chosen
            .monitor
            .clone()
            .unwrap_or_else(|| format!("{}.monitor", chosen.device.id))
    } else {
        chosen.device.id.clone()
    };
    Some((name, chosen.index))
}

pub(crate) async fn resolve(route: Route, id: &str) -> Result<(String, Option<u64>)> {
    let (kind, default) = if route == Route::Mic {
        ("sources", "get-default-source")
    } else {
        ("sinks", "get-default-sink")
    };
    let entries = parse(&query(&["-f", "json", "list", kind]).await?)?;
    let default = if entries.iter().any(|e| e.device.id == id) {
        String::new()
    } else {
        String::from_utf8(query(&[default]).await?)?
    };
    select(&entries, route, id, default.trim()).context("No audio device")
}
#[test]
fn echo_source_and_monitor_are_separate() {
    let devices=parse(br#"[{"name":"usb","description":"USB headset"},{"name":"out.monitor"},{"name":"echo_cancel.source"}]"#).unwrap();
    assert_eq!(devices.len(), 2);
    assert_eq!(
        select(&devices, Route::Mic, "usb", "")
            .map(|d| d.0)
            .as_deref(),
        Some("usb")
    );
    assert_eq!(
        select(&devices, Route::Mic, "", "usb")
            .map(|d| d.0)
            .as_deref(),
        Some("echo_cancel.source")
    );
    assert_eq!(
        select(&devices, Route::Monitor, "gone", "usb")
            .map(|d| d.0)
            .as_deref(),
        Some("usb.monitor")
    );
}
