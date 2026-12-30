use crate::{
    Report, Step,
    peer::{Peer, Sender},
};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use tokio::time::{Duration, sleep, timeout};
use webrtc::data_channel::DataChannelEvent::*;

pub(crate) async fn send(peer: &Peer, value: Value) -> Result<()> {
    peer.dc.send_text(&value.to_string()).await?;
    Ok(())
}
async fn receive(peer: &Peer, report: &mut Report, prefix: Option<&str>) -> Result<()> {
    loop {
        match peer.dc.poll().await {
            Some(OnMessage(msg)) => {
                let Ok(v) = serde_json::from_slice::<Value>(&msg.data) else {
                    report.issues.push("invalid JSON");
                    return Ok(());
                };
                match v["type"].as_str() {
                    Some("audio_clear") if report.expect_clear && v["event_id"].is_string() => {
                        report.expect_clear = false;
                    }
                    Some("computer.command.results") => report.record(&v),
                    Some("input.text.append") => {
                        if v["source"] != "typed"
                            || !v["event_id"].is_string()
                            || !v["submission_id"].is_string()
                            || v["event_id"] == v["submission_id"]
                            || v["text"].as_str().is_none_or(|s| s.trim().is_empty())
                        {
                            report.issues.push("invalid typed input");
                            return Ok(());
                        }
                        if let Some(prefix) = prefix
                            && !v["text"].as_str().unwrap_or_default().starts_with(prefix)
                        {
                            report.issues.push("wrong planner input");
                        }
                        report.inputs += 1;
                        send(
                            peer,
                            json!({"type":"input.accepted","client_event_id":v["event_id"]}),
                        )
                        .await?;
                    }
                    _ => report.issues.push("unexpected message"),
                }
                return Ok(());
            }
            Some(OnClose | OnError) | None => bail!("channel closed"),
            _ => {}
        }
    }
}
async fn gate(label: &'static str) -> Result<()> {
    println!("STEP {label}");
    let n =
        tokio::task::spawn_blocking(|| std::io::stdin().read_line(&mut String::new())).await??;
    ensure!(n > 0);
    Ok(())
}

async fn stopped(peer: &Peer, report: &mut Report) -> Result<()> {
    const MAX_AUDIO_AFTER_STOP: Duration = Duration::from_millis(100);
    const SAMPLES_PER_SECOND: usize = 48_000;
    gate("stop").await?;
    let counts = || {
        (
            *peer.media.sound.borrow(),
            peer.media.frames.load(std::sync::atomic::Ordering::Relaxed),
        )
    };
    let before = counts();
    gate("off").await?;
    let settle = sleep(Duration::from_secs(1));
    let _ = timeout(Duration::from_secs(1), async {
        while receive(peer, report, None).await.is_ok() {}
    })
    .await;
    settle.await;
    let settled = counts();
    sleep(Duration::from_secs(1)).await;
    let after = counts();
    if after != settled {
        report.issues.push("media a second after visible off");
    }
    let (samples, pictures) = (after.0 - before.0, after.1 - before.1);
    println!("{samples} samples and {pictures} pictures after shortcut");
    if samples > SAMPLES_PER_SECOND * MAX_AUDIO_AFTER_STOP.as_millis() as usize / 1_000 {
        report.issues.push("audio after stop");
    }
    if report.inputs != 0 {
        report.issues.push("input after stop");
    }
    Ok(())
}

async fn play(
    peer: &Peer,
    audio: Option<Sender>,
    mut steps: Vec<Step>,
    report: &mut Report,
) -> Result<()> {
    ensure!(matches!(peer.dc.poll().await, Some(OnOpen)));
    if matches!(steps.first(), Some(Step::Gate("connecting"))) {
        gate("connecting").await?;
        steps.remove(0);
    }
    if matches!(steps.first(), Some(Step::Stopped)) {
        return stopped(peer, report).await;
    }
    send(
        peer,
        json!({"type":"session.created","session":{"state_revision":1}}),
    )
    .await?;
    let mut ids = std::collections::HashSet::new();
    let mut minimum = None;
    let mut seq = 0;
    let mut steps = steps.into_iter().peekable();
    while let Some(step) = steps.next() {
        match step {
            Step::Send(v) => send(peer, v).await?,
            Step::Batch(mut commands) => {
                for (_, command, _) in &mut commands {
                    if command["from"] == "red-rectangle-handle" {
                        let picture = peer.media.picture.borrow();
                        let (x, y) = picture
                            .as_ref()
                            .and_then(|p| p.rectangle_handle())
                            .context("No moved red rectangle in the shared picture")?;
                        command["from"] = json!({"x": x, "y": y});
                        println!("Rectangle handle at {x}, {y}");
                    }
                }
                seq += 1;
                let updates: Vec<_> = commands
                    .iter()
                    .map(|(id, body, _)| {
                        ids.insert(*id);
                        json!({"op":"ready","command_id":id,"command":body})
                    })
                    .collect();
                report.sent = ids.len();
                send(
                    peer,
                    json!({"type":"computer.commands","batch_seq":seq,"updates":updates}),
                )
                .await?;
                if matches!(steps.peek(), Some(Step::Pending)) {
                    continue;
                }
                if matches!(steps.peek(), Some(Step::Stopped)) {
                    return stopped(peer, report).await;
                }
                let started = tokio::time::Instant::now();
                while !ids
                    .iter()
                    .all(|id| report.received.iter().any(|r| r.0 == *id))
                {
                    receive(peer, report, None).await?;
                    if minimum.is_some_and(|ms| started.elapsed() < Duration::from_millis(ms))
                        && !report.received.is_empty()
                    {
                        report.issues.push("answered before timeout");
                    }
                }
            }
            Step::Results => {
                while report.received.len() < report.sent {
                    receive(peer, report, None).await?;
                }
            }
            Step::Pending => {}
            Step::Silence(ms) => minimum = Some(ms),
            Step::Picture => {
                let mut frames = peer.media.picture.subscribe();
                let _first = frames.wait_for(Option::is_some).await?;
            }
            Step::Directive(prefix) => {
                let before = report.inputs;
                while report.inputs == before {
                    receive(peer, report, Some(prefix)).await?;
                }
            }
            Step::Pixel(x, y, color) => {
                let mut frames = peer.media.picture.subscribe();
                if !matches!(
                    timeout(
                        Duration::from_secs(5),
                        frames.wait_for(|f| f.as_ref().is_some_and(|p| p.matches(x, y, color)))
                    )
                    .await,
                    Ok(Ok(_))
                ) {
                    report.issues.push("missing picture colour");
                }
            }
            Step::Listen => {
                let mut samples = peer.media.sound.subscribe();
                let _heard = samples.wait_for(|n| *n > 0).await?;
            }
            Step::Pause(ms) => sleep(Duration::from_millis(ms)).await,
            Step::Speak => audio.as_ref().context("No audio")?.speak().await?,
            Step::Gate(label) => gate(label).await?,
            Step::Settings(expected) => {
                if !settings_match(&expected)? {
                    report.issues.push("saved settings do not match");
                }
            }
            Step::Stopped => return stopped(peer, report).await,
            Step::DropLink => return Ok(()),
        }
    }
    // Catch duplicates in separate messages, including after the last batch.
    let _ = timeout(Duration::from_millis(300), async {
        while receive(peer, report, None).await.is_ok() {}
    })
    .await;
    let _ = send(peer, json!({"type":"session.closed"})).await;
    sleep(Duration::from_millis(50)).await;
    Ok(())
}

pub async fn run(peer: Peer, audio: Option<Sender>, steps: Vec<Step>, limit: Duration) -> Report {
    let mut report = Report::new(&steps);
    match timeout(limit, play(&peer, audio, steps, &mut report)).await {
        Ok(Ok(())) => {}
        Ok(Err(_)) => report.issues.push("session failed"),
        Err(_) => report.issues.push("session timed out"),
    }
    report.samples = *peer.media.sound.borrow();
    report.frames = peer.media.frames.load(std::sync::atomic::Ordering::Relaxed);
    let _ = peer.pc.close().await;
    report
}

pub(crate) fn settings_match(expected: &serde_json::Map<String, Value>) -> Result<bool> {
    let dir = std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::home_dir().map(|p| p.join(".config")))
        .context("No config directory")?;
    let saved: Value = serde_json::from_slice(&std::fs::read(dir.join("othersky/settings.json"))?)?;
    Ok(expected
        .iter()
        .all(|(key, value)| saved.get(key) == Some(value)))
}
