//! pacat lets PulseAudio rescue a lost monitor by moving its recording
//! to the default microphone. Even a single such block would bypass mute.
use anyhow::{Context as _, Result, ensure};
use libpulse_binding::{
    context::{self, Context},
    def::BufferAttr,
    mainloop::standard::Mainloop,
    proplist::Proplist,
    sample::{Format, Spec},
    stream::{self, PeekResult, Stream},
    time::MicroSeconds,
};
use tokio::sync::mpsc;

pub async fn record(device: &str, callback: &mut super::Callback) -> Result<()> {
    let (tx, mut rx) = mpsc::channel(4);
    let name = device.to_owned();
    let task = tokio::task::spawn_blocking(move || read(&name, tx));
    while let Some(block) = rx.recv().await {
        callback(&block);
    }
    task.await?
}

fn read(device: &str, out: mpsc::Sender<[i16; 960]>) -> Result<()> {
    let mut main = Mainloop::new().context("No PulseAudio mainloop")?;
    let mut ctx = Context::new(&main, "Othersky").context("No PulseAudio context")?;
    ctx.connect(None, context::FlagSet::NOAUTOSPAWN, None)?;
    let mut stream = None;
    let mut block = [0i16; 960];
    let mut n = 0;
    while !out.is_closed() {
        // A bounded wait also lets cancellation stop a silent recording.
        main.prepare(Some(MicroSeconds(50_000)))?;
        main.poll()?;
        main.dispatch()?;
        match ctx.get_state() {
            context::State::Ready => (),
            context::State::Failed | context::State::Terminated => {
                anyhow::bail!("Audio server unavailable")
            }
            _ => continue,
        }
        let Some(s): Option<&mut Stream> = stream.as_mut() else {
            let mut props = Proplist::new().context("No audio properties")?;
            props
                .set_str("node.dont-reconnect", "true")
                .ok()
                .context("Missing monitor policy")?;
            let spec = Spec {
                format: Format::S16le,
                rate: 48000,
                channels: 1,
            };
            let mut s =
                Stream::new_with_proplist(&mut ctx, "Computer sound", &spec, None, &mut props)
                    .context("No monitor stream")?;
            let limits = BufferAttr {
                maxlength: u32::MAX,
                fragsize: 3840,
                ..Default::default()
            };
            s.connect_record(
                Some(device),
                Some(&limits),
                stream::FlagSet::DONT_MOVE | stream::FlagSet::ADJUST_LATENCY,
            )?;
            stream = Some(s);
            continue;
        };
        match s.get_state() {
            stream::State::Ready => (),
            stream::State::Failed | stream::State::Terminated => {
                anyhow::bail!("Monitor disconnected")
            }
            _ => continue,
        }
        ensure!(
            s.get_device_name().as_deref() == Some(device),
            "Audio monitor changed"
        );
        while s.readable_size().unwrap_or_default() > 0 {
            match s.peek()? {
                PeekResult::Empty => break,
                PeekResult::Hole(_) => n = 0,
                PeekResult::Data(bytes) => {
                    for pair in bytes.as_chunks::<2>().0 {
                        block[n] = i16::from_le_bytes(*pair);
                        n += 1;
                        if n == block.len() {
                            if out.blocking_send(block).is_err() {
                                return Ok(());
                            }
                            n = 0;
                        }
                    }
                }
            }
            s.discard()?;
        }
    }
    Ok(())
}
