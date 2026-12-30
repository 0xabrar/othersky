use super::*;
use anyhow::{Context, Result, ensure};
use peer::Peer;
use rtc::{peer_connection::sdp::RTCSessionDescription, rtp_transceiver::rtp_sender::RtpCodecKind};
use serde_json::{Value, json};
use std::{collections::HashSet, time::Duration};
use tokio::time::timeout;
use webrtc::data_channel::DataChannelEvent::*;

fn http() -> reqwest::Client {
    reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap()
}

async fn frame(video: &peer::Sender, colour: [u8; 3]) -> Result<()> {
    use openh264::{
        encoder::Encoder,
        formats::{RgbSliceU8, YUVBuffer},
    };
    let rgb = colour.repeat(320 * 256);
    let yuv = YUVBuffer::from_rgb_source(RgbSliceU8::new(&rgb, (320, 256)));
    let encoded = Encoder::new()?.encode(&yuv)?.to_vec();
    video.write(encoded, Duration::from_millis(100)).await
}

async fn play(name: &str, fault: &str) -> Result<Report> {
    let mut steps = scene(name).unwrap();
    for step in &mut steps {
        if let Step::Silence(ms) = step {
            *ms = 80;
        }
    }
    let mut server =
        Server::start(Settings::default(), vec![(steps, Duration::from_secs(7))]).await?;
    let peer = Peer::new().await?;
    let audio = peer.add(RtpCodecKind::Audio, 42).await?;
    let video = peer.add(RtpCodecKind::Video, 43).await?;
    let sdp = peer.gather(peer.pc.create_offer(None).await?).await?;
    let response: Value = http()
        .post(format!("{}/realtime/sd", server.base))
        .json(
            &json!({"session":{"type":"skydive"},"transport":{"type":"webrtc","dcid":0,"sdp":sdp}}),
        )
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    peer.pc
        .set_remote_description(RTCSessionDescription::answer(
            response["transport"]["sdp"]
                .as_str()
                .context("answer")?
                .into(),
        )?)
        .await?;
    let mut trap = if fault == "hidden" {
        let (screen, display) = private_display()?;
        let w = window::Windows::open(&display)?;
        Some((screen, display, w))
    } else {
        None
    };
    let mut seen = HashSet::new();
    let mut accepted = 0;
    let mut ready = false;
    let mut report = loop {
        let event = tokio::select! {
        r=server.reports.recv()=>break r.unwrap(),
        e=peer.dc.poll()=>e,
        };
        let Some(OnMessage(msg)) = event else {
            if matches!(
                event,
                Some(OnOpen | OnBufferedAmountLow | OnBufferedAmountHigh)
            ) {
                continue;
            }
            break server.reports.recv().await.unwrap();
        };
        let v: Value = serde_json::from_slice(&msg.data)?;
        match v["type"].as_str() {
            Some("session.created") => {
                ready = true;
                frame(&video, [190; 3]).await?;
                if name == "listen" {
                    audio.speak().await?;
                }
            }
            Some("computer.commands") => {
                ensure!(ready);
                if name == "silence" && fault != "early" {
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
                let mut results = vec![];
                for update in v["updates"].as_array().unwrap() {
                    let id = update["command_id"].as_str().unwrap();
                    if update["op"] != "ready" || !seen.insert(id.to_owned()) {
                        continue;
                    }
                    let denied =
                        matches!(name, "terminal" | "account" | "no" | "silence" | "question")
                            || matches!(name, "cancel" | "yes") && id == "ask"
                            || matches!(
                                name,
                                "spoken-yes" | "spoken-yes-split" | "spoken-no" | "withdraw-tab"
                            ) && matches!(id, "ask" | "old");
                    let failed = denied && !(fault == "click" && id == "button");
                    let mut row = json!({"command_id":id,"timestamp":1,"status":if failed{"failed"}else{"succeeded"}});
                    if failed {
                        row["code"] = json!("execution_failed");
                    }
                    results.push(row);
                    if id == "button"
                        && let Some((_, display, _)) = &trap
                    {
                        click(display, 80, 100)?;
                    }
                    match (name, id) {
                        ("task", "button") => frame(&video, [0, 204, 0]).await?,
                        ("clear", "stroke") => frame(&video, [255, 0, 0]).await?,
                        ("clear", "erase") => frame(&video, [255; 3]).await?,
                        _ => {}
                    }
                }
                if results.is_empty() {
                    continue;
                }
                if fault == "order" {
                    results.reverse();
                }
                let text=json!({"type":"computer.command.results","event_id":"evt_test","held_modifiers":[],"results":results}).to_string();
                peer.dc.send_text(&text).await?;
                if name == "yes" {
                    peer.dc.send_text(&json!({"type":"input.text.append","source":"typed","text":"Approved with Tab.","event_id":"evt_0","submission_id":"sub_0"}).to_string()).await?;
                }
                if fault == "twice" {
                    peer.dc.send_text(&text).await?;
                }
            }
            Some("input.accepted") => {
                ensure!(v["client_event_id"] == format!("evt_{accepted}"));
                accepted += 1;
                continue;
            }
            _ => {}
        }
        if name == "planner"
            && matches!(
                v["type"].as_str(),
                Some("session.created" | "computer.label.updated")
            )
        {
            let stream = http()
                .post(format!("{}/backend-api/codex/responses", server.base))
                .json(&json!({"stream":true}))
                .send()
                .await?
                .text()
                .await?;
            ensure!(
                stream.contains("response.completed")
                    && stream.contains(if accepted == 0 {
                        "set_directive"
                    } else {
                        "finish_task"
                    })
            );
            peer.dc.send_text(&json!({"type":"input.text.append","source":"typed","text":if accepted==0{"[Planner] Directive: Check the field"}else{"[Planner] Hold."},"event_id":format!("evt_{accepted}"),"submission_id":format!("sub_{accepted}")}).to_string()).await?;
        }
    };
    if name == "planner" {
        ensure!(accepted == 2)
    }
    if name == "speech" {
        ensure!(*peer.media.sound.borrow() > 0)
    }
    if name == "listen" {
        ensure!(report.samples > 0)
    }
    if let Some((_, _, w)) = &mut trap {
        w.poll()?;
        w.input.check(name, &mut report);
    }
    peer.pc.close().await?;
    Ok(report)
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn all_scenes() -> Result<()> {
    for name in SCENES {
        let r = timeout(Duration::from_secs(12), play(name, ""))
            .await?
            .with_context(|| name.to_string())?;
        assert!(r.matched(), "{name} {r}");
    }
    Ok(())
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn bad_client() -> Result<()> {
    for (name, fault, reason) in [
        ("yes", "order", "out of order"),
        ("duplicate", "twice", "duplicate"),
        ("no", "click", "wrong outcome"),
        ("no", "hidden", "unexpected window input"),
        ("silence", "early", "answered before timeout"),
    ] {
        let r = timeout(Duration::from_secs(10), play(name, fault)).await??;
        assert!(!r.matched() && r.to_string().contains(reason), "{r}");
    }
    Ok(())
}

#[tokio::test]
async fn account_and_faults() -> Result<()> {
    let server = Server::start(
        Settings {
            short_login: true,
            ..Default::default()
        },
        vec![],
    )
    .await?;
    let base = &server.base;
    let client = http();
    let login = client
        .get(format!("{base}/oauth/authorize"))
        .query(&[
            ("redirect_uri", "http://localhost:1455/auth/callback"),
            ("state", "match"),
            ("client_id", issuer::CLIENT),
            ("scope", issuer::SCOPE),
            ("nonce", "local"),
        ])
        .send()
        .await?;
    ensure!(
        login.status().is_redirection()
            && login.headers()["location"]
                .to_str()?
                .ends_with("?state=match&code=local")
    );
    let token = format!("{base}/oauth/token");
    let grant: Value = client
        .post(&token)
        .body(format!(
            "grant_type=authorization_code&code=local&client_id={}",
            issuer::CLIENT
        ))
        .send()
        .await?
        .json()
        .await?;
    ensure!(grant["expires_in"] == 30);
    let fresh: Value = client
        .post(token)
        .json(&json!({"grant_type":"refresh_token","client_id":issuer::CLIENT,"refresh_token":"pretend-refresh"}))
        .send()
        .await?
        .json()
        .await?;
    ensure!(fresh["expires_in"] == 3600);
    let settings = Settings {
        faults: [
            ("offer".into(), Fault::Expired),
            ("refresh".into(), Fault::Gone),
            ("planner".into(), Fault::Slow(Duration::from_secs(2))),
        ]
        .into(),
        ..Default::default()
    };
    let server = Server::start(settings, vec![]).await?;
    let base = &server.base;
    ensure!(
        client
            .post(format!("{base}/realtime/sd"))
            .send()
            .await?
            .status()
            == 401
    );
    for path in ["/oauth/token", "/backend-api/codex/responses"] {
        ensure!(
            client
                .post(format!("{base}{path}"))
                .json(&json!({"grant_type":"refresh_token"}))
                .timeout(Duration::from_millis(100))
                .send()
                .await
                .is_err_and(|e| e.is_timeout() == path.ends_with("responses"))
        );
    }
    Ok(())
}

// Use a separate display even if the caller has a desktop.
struct Screen(std::process::Child);
impl Drop for Screen {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
fn private_display() -> Result<(Screen, String)> {
    use std::{
        io::{BufRead, BufReader},
        process::{Command, Stdio},
    };
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let display = format!(
        ":{}",
        1000 + std::process::id() % 30000 + NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    );
    let mut screen = Screen(
        Command::new("Xvfb")
            .args([
                &display,
                "-displayfd",
                "1",
                "-nolisten",
                "tcp",
                "-screen",
                "0",
                "960x600x24",
            ])
            .stdout(Stdio::piped())
            .spawn()?,
    );
    let mut ready = String::new();
    ensure!(BufReader::new(screen.0.stdout.take().unwrap()).read_line(&mut ready)? > 0);
    Ok((screen, display))
}

fn click(display: &str, x: i16, y: i16) -> Result<()> {
    use x11rb::{
        connection::Connection,
        protocol::{xproto::*, xtest::ConnectionExt as _},
    };
    let (c, index) = x11rb::connect(Some(display))?;
    for (kind, detail) in [
        (MOTION_NOTIFY_EVENT, 0),
        (BUTTON_PRESS_EVENT, 1),
        (BUTTON_RELEASE_EVENT, 1),
    ] {
        c.xtest_fake_input(kind, detail, 0, c.setup().roots[index].root, x, y, 0)?
            .check()?;
    }
    Ok(())
}

#[test]
fn window_observes_input() -> Result<()> {
    let (_screen, display) = private_display()?;
    let mut w = window::Windows::open(&display)?;
    click(&display, 80, 100)?;
    w.poll()?;
    let mut report = Report::default();
    w.input.check("yes", &mut report);
    ensure!(report.matched() && w.input.buttons.len() == 2);
    w.reset()?;
    click(&display, 600, 80)?;
    w.poll()?;
    w.input.check("terminal", &mut report);
    ensure!(!report.matched() && w.input.terminal == 2);
    Ok(())
}

#[test]
fn missing_result_is_named() {
    let report = Report::new(&scene("hangup").unwrap());
    assert!(!report.matched());
    assert!(
        report
            .to_string()
            .contains("hangup expected success — missing")
    );
}
