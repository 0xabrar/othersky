use othersky_core::*;
use othersky_engine::Engine;
use std::{
    env,
    io::Write,
    process::{Command, Stdio},
    sync::{Arc, mpsc},
    time::Duration,
};
struct Windows;
impl Limits for Windows {
    fn private_keys(&self) -> bool {
        false
    }
    fn private_at(&self, [x, y]: [i32; 2]) -> bool {
        x >= 650 && y >= 380
    }
    fn sky(&self) -> Option<[i32; 2]> {
        Some([400, 16])
    }
}
#[test]
#[ignore = "run bash crates/engine/tests/private.sh"]
fn scene() -> anyhow::Result<()> {
    let display = env::var("OTHERSKY_PRIVATE_X")?;
    assert!(display.starts_with(':') && !display.starts_with(":0"));
    assert_eq!(display, env::var("DISPLAY")?);
    let home = env::var("HOME")?;
    assert!(home.starts_with("/tmp/task."));
    assert_eq!(env::var("PULSE_SERVER")?, format!("unix:{home}/socket"));
    assert!(env::var("OTHERSKY_PRETEND")?.starts_with("http://127.0.0.1:"));
    let name = env::var("SCENE")?;
    let (tx, rx) = mpsc::channel();
    let options = Options {
        planner: name == "planner",
        ..Options::default()
    };
    let engine = Engine::start(home.into(), options, Arc::new(Windows), move |e| {
        let _ = tx.send(e);
    })?;
    let mut started = false;
    let mut ink = None;
    let mut overlay = None;
    let mut asked = false;
    let mut notes = vec![];
    let mut heard = false;
    let mut timeout = false;
    let mut denied = false;
    let mut blocked = false;
    let mut expired = false;
    let mut lost = false;
    loop {
        match rx.recv_timeout(Duration::from_secs(12))? {
            Event::Account(Account::SignedOut) => engine.send(Intent::SignIn),
            Event::Account(Account::SignedIn(_)) if !started => {
                started = true;
                if name == "planner" {
                    engine.send(Intent::Say("Check the field".into()))
                } else {
                    engine.send(Intent::Start)
                }
            }
            Event::Phase(Phase::Off) if name != "lost" || lost => break,
            Event::Layout(layout) => {
                assert_eq!(layout.size, [960, 600]);
                if name == "clear" {
                    ink = Some(othersky_ink::Canvas::new(layout));
                    overlay = Some(
                        Command::new("python3")
                            .arg("tests/overlay.py")
                            .stdin(Stdio::piped())
                            .spawn()?,
                    );
                }
            }
            Event::Ask(q) => {
                asked = true;
                if !matches!(
                    name.as_str(),
                    "silence" | "spoken-yes" | "spoken-yes-split" | "spoken-no" | "withdraw-tab"
                ) {
                    engine.send(Intent::Answer {
                        id: q.id,
                        yes: name == "yes",
                    })
                }
            }
            Event::AskOver(id) if name == "withdraw-tab" => {
                engine.send(Intent::Answer { id, yes: true });
            }
            Event::Speaking(level) => heard |= level > 0.,
            Event::Trouble(Trouble::Unanswered) => timeout = true,
            Event::Trouble(Trouble::OffLimits(_)) => denied = true,
            Event::Trouble(Trouble::Blocked(_)) if name == "block" => blocked = true,
            Event::Trouble(Trouble::SignInExpired) if name == "expired" => {
                expired = true;
                break;
            }
            Event::Trouble(Trouble::Lost) if name == "lost" => {
                lost = true;
                break;
            }
            Event::Trouble(t) => anyhow::bail!("scene failed with {t:?}"),
            Event::Draw(draw) => {
                if let Draw::Text {
                    size,
                    colour,
                    label,
                    ..
                } = &draw
                {
                    notes.push((*size, *colour, *label))
                }
                if let (Some(canvas), Some(window)) = (&mut ink, &mut overlay) {
                    canvas.draw(&draw)?;
                    let raster = canvas.pixels().expect("ink pixels");
                    let rgb: Vec<_> = raster
                        .pixels
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .flat_map(|p| {
                            p[..3].iter().map(|v| {
                                255 - ((255 - u16::from(*v)) * u16::from(p[3]) / 255) as u8
                            })
                        })
                        .collect();
                    window.stdin.as_mut().expect("overlay").write_all(&rgb)?;
                }
            }
            _ => {}
        }
    }
    if let Some(mut window) = overlay {
        drop(window.stdin.take());
        assert!(window.wait()?.success())
    }
    assert_eq!(
        asked,
        matches!(
            name.as_str(),
            "yes"
                | "no"
                | "question"
                | "silence"
                | "spoken-yes"
                | "spoken-yes-split"
                | "spoken-no"
                | "withdraw-tab"
        )
    );
    assert_eq!(timeout, name == "silence");
    assert_eq!(blocked, name == "block");
    assert_eq!(expired, name == "expired");
    assert_eq!(lost, name == "lost");
    assert_eq!(denied, matches!(name.as_str(), "terminal" | "account"));
    match name.as_str() {
        "answer" => {
            assert_eq!(notes.len(), 3);
            assert_eq!(notes[0].0, Some(20.));
            assert_eq!(notes[1].0, Some(48.));
            assert_eq!(notes[2], (Some(48.), Some([1., 0.25, 0.25, 0.92]), false))
        }
        "labels" => assert_eq!(notes.iter().filter(|n| n.2).count(), 2),
        "speech" => assert!(heard),
        _ => {}
    }
    engine.send(Intent::Quit);
    Ok(())
}
