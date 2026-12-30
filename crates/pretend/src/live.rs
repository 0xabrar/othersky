//! A loopback peer controlled by JSON lines on stdin. Each offer gets a new subscription,
//! so steps queued before a disconnect cannot run on the next desktop.
use crate::{Server, peer::Peer, session::send};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    io::Write,
    sync::atomic::{AtomicU64, Ordering::Relaxed},
    time::{SystemTime, UNIX_EPOCH},
};
use tokio::{
    sync::broadcast,
    time::{Duration, Instant, sleep_until},
};
use webrtc::data_channel::DataChannelEvent::*;

pub async fn live() -> Result<()> {
    let (tx, _) = broadcast::channel(4096);
    let server = Server::serve(Default::default(), vec![], Some(tx.clone())).await?;
    println!("OTHERSKY_PRETEND={}", server.base);
    for line in std::io::stdin().lines() {
        if tx.send(line?).is_err() {
            event(json!({"event":"error","message":"no open session"}));
        }
    }
    Ok(())
}
fn ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
}
fn event(mut row: Value) {
    row["ms"] = ms().into();
    println!("{row}");
}

#[derive(Default)]
pub(crate) struct Times {
    first_frame: AtomicU64,
    last_frame: AtomicU64,
    first_sound: AtomicU64,
    last_sound: AtomicU64,
}
impl Times {
    pub fn frame(&self, width: usize, height: usize, rgb: &[u8]) {
        let t = ms();
        let _ = self.first_frame.compare_exchange(0, t, Relaxed, Relaxed);
        self.last_frame.store(t, Relaxed);
        let pixel = |x, y| {
            let i: usize = 3 * (y * width + x);
            &rgb[i..i + 3]
        };
        println!(
            "{}",
            json!({"event":"frame","ms":t,"width":width,"height":height,
  "rgb":[pixel(width*15/100,height*30/100),pixel(width/2,height/2),pixel(width*3/4,height*3/4)]})
        );
    }
    pub fn sound(&self, n: usize) {
        let t = ms();
        let _ = self.first_sound.compare_exchange(0, t, Relaxed, Relaxed);
        self.last_sound.store(t, Relaxed);
        println!("{}", json!({"event":"sound","ms":t,"samples":n}));
    }
}

pub async fn run(peer: Peer, tx: broadcast::Sender<String>) {
    if let Err(e) = play(&peer, tx).await {
        event(json!({"event":"error","message":e.to_string()}))
    }
    let _ = peer.pc.close().await;
    let m = &peer.media;
    let t = m.live.get().unwrap();
    event(
        json!({"event":"end","frames":m.frames.load(Relaxed),"samples":*m.sound.borrow(),
 "first_frame":t.first_frame.load(Relaxed),"last_frame":t.last_frame.load(Relaxed),
 "first_sound":t.first_sound.load(Relaxed),"last_sound":t.last_sound.load(Relaxed)}),
    );
}

async fn play(peer: &Peer, tx: broadcast::Sender<String>) -> Result<()> {
    ensure!(
        matches!(peer.dc.poll().await, Some(OnOpen)),
        "channel did not open"
    );
    send(
        peer,
        json!({"type":"session.created","session":{"state_revision":1}}),
    )
    .await?;
    let mut steps = tx.subscribe();
    let mut pending = std::collections::HashMap::new();
    let mut seq = 0u64;
    let mut question = None;
    let mut denied = None;
    let mut next = Instant::now();
    event(json!({"event":"open"}));
    loop {
        tokio::select! {
            incoming = peer.dc.poll() => {
                let msg = match incoming {
                    Some(OnMessage(msg)) => msg,
                    Some(OnClose | OnError) | None => return Ok(()),
                    _ => continue,
                };
                let v: Value = serde_json::from_slice(&msg.data)?;
                if v["type"] == "input.text.append" {
                    if v["text"] == "Approved with Tab." && question.is_some() {
                        event(json!({"event":"answer","yes":true,"id":question.take()}));
                        denied = None;
                    } else {
                        event(json!({"event":"typed","text":v["text"]}));
                    }
                    send(
                        peer,
                        json!({"type":"input.accepted","client_event_id":v["event_id"]}),
                    )
                    .await?;
                }
                if let Some(results) = v["results"].as_array() {
                    for r in results {
                        if let Some((id, expected)) =
                            pending.remove(r["command_id"].as_str().unwrap_or_default())
                        {
                            let ok = r["status"] == "succeeded";
                            event(
                                json!({"event":"result","id":id,"ok":ok,"expected":expected,"matched":ok==expected}),
                            );
                            // Yes and no both return a failed result. Only yes sends an approval immediately afterwards.
                            if question.as_ref() == Some(&id) {
                                denied = Some(Instant::now() + Duration::from_secs(1));
                            }
                        }
                    }
                }
            }
            _ = sleep_until(denied.unwrap_or(next)), if denied.is_some() => {
                event(json!({"event":"answer","yes":false,"id":question.take()}));
                denied = None;
            }
            line = async { sleep_until(next).await; steps.recv().await }, if pending.is_empty() || question.is_some() => {
                let Ok(row) = serde_json::from_str::<Value>(&line?) else {
                    event(json!({"event":"error","message":"invalid JSON"}));
                    continue;
                };
                if let Some(ms) = row.as_u64() {
                    next = Instant::now() + Duration::from_millis(ms);
                } else if let Some(name) = row.as_str() {
                    event(json!({"event":"gate","name":name}));
                } else if let Some(path) = row["picture"].as_str() {
                    let saved = (|| -> Result<()> {
                        let image = peer.media.picture.borrow().clone().context("no picture")?;
                        let mut file = std::fs::File::create_new(path)?;
                        write!(
                            file,
                            "P6\n{} {}\n255\n",
                            image.width,
                            image.rgb.len() / 3 / image.width
                        )?;
                        file.write_all(&image.rgb)?;
                        Ok(())
                    })();
                    match saved {
                        Ok(()) => event(json!({"event":"picture","path":path})),
                        Err(e) => event(json!({"event":"error","message":e.to_string()})),
                    }
                } else if let Some(expected) = row["settings"].as_object() {
                    event(
                        json!({"event":"settings","matched":crate::session::settings_match(expected)?}),
                    );
                } else if let (Some(id), Some(ok), Some(_)) = (
                    row["id"].as_str(),
                    row["ok"].as_bool(),
                    row["command"]["type"].as_str(),
                ) {
                    let mut cmd = row["command"].clone();
                    if cmd["from"] == "red-rectangle-handle" {
                        let Some((x, y)) = peer
                            .media
                            .picture
                            .borrow()
                            .as_ref()
                            .and_then(|p| p.rectangle_handle())
                        else {
                            event(json!({"event":"error","message":"no red rectangle"}));
                            continue;
                        };
                        cmd["from"] = json!({"x":x,"y":y});
                    }
                    seq += 1;
                    let key = format!("live-{seq}");
                    pending.insert(key.clone(), (id.to_owned(), ok));
                    if cmd["type"] == "computer.confirm" {
                        question = Some(id.to_owned());
                    }
                    send(peer,json!({"type":"computer.commands","batch_seq":seq,"updates":[{"op":"ready","command_id":key,"command":cmd}]})).await?;
                } else {
                    event(json!({"event":"error","message":"unknown step"}));
                }
            }
        }
    }
}
