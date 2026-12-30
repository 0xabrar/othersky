use anyhow::Result;
use othersky_core::Share;
use othersky_senses::{Look, Screen, Unplugged};
use std::{process::Command, time::Instant};
use x11rb::{
    connection::Connection,
    protocol::xproto::{ConnectionExt as _, CreateGCAux, Rectangle},
};
#[test]
#[ignore = "run via tests/private.sh"]
fn virtual_desktop() -> Result<()> {
    assert_eq!(std::env::var("OTHERSKY_PRIVATE")?, "yes");
    let (c, n) = x11rb::connect(None)?;
    let root = &c.setup().roots[n];
    let w = root.width_in_pixels;
    let h = root.height_in_pixels;
    let mut s = Screen::open(&Share::Primary)?;
    assert!(matches!(s.take()?, Look::New(_)));
    let before = Instant::now();
    for _ in 0..50 {
        assert!(matches!(s.take()?, Look::Same))
    }
    let idle = before.elapsed().as_secs_f64() * 20.;
    let gc = c.generate_id()?;
    c.create_gc(
        gc,
        root.root,
        &CreateGCAux::new().foreground(root.white_pixel),
    )?;
    let mut ms = 0.;
    for i in 0..20 {
        c.poly_fill_rectangle(
            root.root,
            gc,
            &[Rectangle {
                x: i * 12,
                y: 0,
                width: 12,
                height: h,
            }],
        )?
        .check()?;
        let start = Instant::now();
        assert!(matches!(s.take()?, Look::New(_)));
        ms += start.elapsed().as_secs_f64() * 1000.;
    }
    eprintln!("{w}x{h} changed {:.3} ms idle {idle:.3} ms", ms / 20.);
    c.warp_pointer(0u32, root.root, 0, 0, 0, 0, 44, 44)?
        .check()?;
    assert!(matches!(s.take()?, Look::New(_)));
    let third = w / 3;
    for (name, x, output) in [
        ("Left", 0, "screen"),
        ("Hidden", third, "none"),
        ("Right", 2 * third, "none"),
    ] {
        assert!(
            Command::new("xrandr")
                .args([
                    "--setmonitor",
                    name,
                    &format!("{third}/250x{h}/300+{x}+0"),
                    output
                ])
                .status()?
                .success()
        );
    }
    // The first screen became "Left", so the one that was shared is gone.
    assert!(s.take().is_err_and(|e| e.is::<Unplugged>()));
    let mut one = Screen::open(&Share::One("Right".into()))?;
    assert_eq!(
        one.layout().screen.desktop,
        [(2 * third).into(), 0, third.into(), h.into()]
    );
    assert!(matches!(one.take()?,Look::New(p) if p.pixels[0]==16));
    assert!(Screen::open(&Share::One("Gone".into())).is_err_and(|e| e.is::<Unplugged>()));
    let mut hidden = Screen::open(&Share::One("Hidden".into()))?;
    c.warp_pointer(0u32, root.root, 0, 0, 0, 0, (2 * third - 1) as i16, 44)?
        .check()?;
    assert!(matches!(hidden.take()?, Look::New(_)));
    assert!(matches!(one.take()?, Look::Same));
    // Fill the hidden monitor up to its edges. Even one filtered pixel
    // reaching its neighbour would produce a different I420 picture.
    c.poly_fill_rectangle(
        root.root,
        gc,
        &[Rectangle {
            x: third as i16,
            y: 0,
            width: third,
            height: h,
        }],
    )?
    .check()?;
    assert!(matches!(hidden.take()?, Look::New(_)));
    assert!(matches!(one.take()?, Look::Same));
    // Another screen goes away. This one stays, with a new epoch.
    assert!(
        Command::new("xrandr")
            .args(["--delmonitor", "Hidden"])
            .status()?
            .success()
    );
    assert!(matches!(one.take()?,Look::Moved(l) if l.epoch==2 && l.screen.id=="Right"));
    assert!(matches!(one.take()?,Look::New(p) if p.epoch==2));
    assert!(hidden.take().is_err_and(|e| e.is::<Unplugged>()));
    assert!(
        Command::new("xrandr")
            .args(["--delmonitor", "Right"])
            .status()?
            .success()
    );
    // Its screen is gone. Not one picture of another screen may follow.
    for _ in 0..3 {
        assert!(one.take().is_err_and(|e| e.is::<Unplugged>()));
    }
    Ok(())
}

use othersky_senses::{ComputerSound, Microphone, Speaker, Voice, devices, level};
use tokio::time::{Duration, sleep, timeout};
use tokio_util::sync::CancellationToken;
fn control(args: &[&str]) -> String {
    let output = Command::new("pactl").args(args).output().unwrap();
    assert!(output.status.success(), "pactl failed");
    String::from_utf8(output.stdout).unwrap().trim().into()
}

async fn wait_for_sink(name: &str) {
    timeout(Duration::from_secs(7), async {
        loop {
            let list = control(&["list", "short", "sinks"]);
            let index = list
                .lines()
                .find(|l| l.split_whitespace().nth(1) == Some(name))
                .unwrap()
                .split_whitespace()
                .next()
                .unwrap();
            if control(&["list", "short", "sink-inputs"])
                .lines()
                .any(|l| l.split_whitespace().nth(1) == Some(index))
            {
                return;
            }
            sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .expect("speaker did not follow device");
}

#[tokio::test]
#[ignore = "run via tests/private.sh"]
async fn private_sound() -> Result<()> {
    assert_eq!(std::env::var("OTHERSKY_PRIVATE")?, "yes");
    assert_eq!(
        std::env::var("PULSE_SERVER")?,
        format!("unix:{}/socket", std::env::var("HOME")?)
    );
    let load = || control(&["load-module", "module-null-sink", "sink_name=usb"]);
    let module = load();
    control(&["set-default-sink", "base"]);
    let list = devices()?;
    assert!(list.speakers.iter().any(|d| d.id == "usb"));
    assert!(list.microphones.iter().any(|d| d.id == "mic"));
    assert!(!list.microphones.iter().any(|d| d.id.ends_with(".monitor")));
    let cancel = CancellationToken::new();
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let _monitor = ComputerSound::open(
        "usb",
        move |frame| {
            let _ = tx.send((frame.len(), level(frame)));
        },
        cancel.clone(),
    )?;
    let (mic, mut input) = tokio::sync::mpsc::unbounded_channel();
    let _mic = Microphone::open(
        "mic",
        move |frame| {
            let _ = mic.send(frame.len());
        },
        cancel.clone(),
    )?;
    let mut speaker = Speaker::open("usb")?;
    speaker.play(&[1000; 960]);
    wait_for_sink("usb").await;
    timeout(Duration::from_secs(6), async {
        loop {
            speaker.play(&[5000; 960]);
            sleep(Duration::from_millis(20)).await;
            while let Ok((len, volume)) = rx.try_recv() {
                assert_eq!(len, 960);
                if volume > 0.01 {
                    return;
                }
            }
        }
    })
    .await?;
    assert_eq!(
        timeout(Duration::from_secs(5), input.recv()).await?,
        Some(960)
    );
    // Only the explicit microphone recording may ever use the default
    // source. Pulse normally rescues the monitor to it on unplug.
    control(&["set-default-source", "mic"]);
    let sources = control(&["list", "short", "sources"]);
    let mic = sources
        .lines()
        .find(|row| row.split_whitespace().nth(1) == Some("mic"))
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap();
    let mic_streams = || {
        control(&["list", "short", "source-outputs"])
            .lines()
            .filter(|row| row.split_whitespace().nth(1) == Some(mic))
            .count()
    };
    assert_eq!(mic_streams(), 1);
    control(&["unload-module", &module]);
    assert_eq!(mic_streams(), 1, "computer sound moved to the microphone");
    eprintln!("waiting for fallback");
    wait_for_sink("base").await;
    load();
    eprintln!("waiting for return");
    wait_for_sink("usb").await;
    speaker.quiet();
    sleep(Duration::from_millis(300)).await;
    assert!(control(&["list", "short", "sink-inputs"]).is_empty());
    eprintln!("checking readback");
    let mut voice = Voice::open("usb");
    voice.read(&"Testing speech. ".repeat(50))?;
    wait_for_sink("usb").await;
    voice.read("Replacement speech.")?;
    sleep(Duration::from_millis(200)).await;
    voice.stop();
    cancel.cancel();
    sleep(Duration::from_millis(300)).await;
    assert!(control(&["list", "short", "sink-inputs"]).is_empty());
    assert!(rx.is_closed() && input.is_closed());
    Ok(())
}
