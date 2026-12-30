use crate::{
    Sent, State,
    peer::{Peer, Stream},
};
use anyhow::{Result, anyhow, ensure};
use bytes::Bytes;
use openh264::{
    OpenH264API,
    encoder::{
        BitRate, Complexity, Encoder, EncoderConfig, FrameRate, IntraFramePeriod, Profile,
        RateControlMode, UsageType,
    },
    formats::YUVSlices,
};
use othersky_core::Picture;
use std::sync::{Arc, atomic::Ordering::Relaxed};
use std::time::{Duration, Instant};
use tokio::{
    sync::{mpsc, oneshot, watch},
    time::{sleep, timeout},
};

pub type Request = (Picture, oneshot::Sender<Result<Sent>>);

fn encoder(rate: u32) -> Result<Encoder> {
    let config = EncoderConfig::new()
        .usage_type(UsageType::ScreenContentRealTime)
        .profile(Profile::Baseline)
        .complexity(Complexity::Low)
        .num_threads(4)
        .max_frame_rate(FrameRate::from_hz(10.))
        .rate_control_mode(RateControlMode::Bitrate)
        .bitrate(BitRate::from_bps(rate))
        .intra_frame_period(IntraFramePeriod::from_num_frames(20))
        .adaptive_quantization(false)
        .background_detection(false)
        .skip_frames(true);
    Ok(Encoder::with_api_config(
        OpenH264API::from_source(),
        config,
    )?)
}

// The safe wrapper exposes bitrate only at construction. SetOption changes
// the running encoder without throwing away reference pictures or forcing IDR.
fn change_rate(enc: &mut Encoder, previous: u32, rate: u32) -> Result<()> {
    use openh264_sys2::{
        ENCODER_OPTION_BITRATE, ENCODER_OPTION_MAX_BITRATE, SBitrateInfo, SPATIAL_LAYER_0,
        SPATIAL_LAYER_ALL,
    };
    let target = (ENCODER_OPTION_BITRATE, SPATIAL_LAYER_ALL);
    let limit = (ENCODER_OPTION_MAX_BITRATE, SPATIAL_LAYER_0);
    // A layer's maximum must never be below its current target.
    let options = if rate > previous {
        [limit, target]
    } else {
        [target, limit]
    };
    for (option, layer) in options {
        let mut info = SBitrateInfo {
            iLayer: layer,
            iBitrate: rate.try_into()?,
        };
        // SAFETY: both options take a synchronous SBitrateInfo*, after the first encode.
        let status = unsafe { enc.raw_api().set_option(option, (&raw mut info).cast()) };
        ensure!(status == 0, "Could not set video rate");
    }
    Ok(())
}

fn encode(enc: &mut Encoder, p: &Picture, key: bool) -> Result<Bytes> {
    let [w, h] = p.size.map(|v| v as usize);
    ensure!(
        (16..=4096).contains(&w)
            && (16..=4096).contains(&h)
            && w % 2 == 0
            && h % 2 == 0
            && p.pixels.len() == w * h * 3 / 2,
        "Invalid picture"
    );
    let (y, uv) = p.pixels.split_at(w * h);
    let (u, v) = uv.split_at(w * h / 4);
    let slice = YUVSlices::new((y, u, v), (w, h), (w, w / 2, w / 2));
    if key {
        enc.force_intra_frame();
    }
    let frame = enc.encode(&slice)?.to_vec();
    Ok(frame.into())
}

pub async fn transmit(
    pc: Peer,
    mut stream: Stream,
    mut input: mpsc::Receiver<Request>,
    log: Arc<crate::log::Counters>,
    state: watch::Receiver<State>,
) {
    let mut last: Option<Sent> = None;
    let mut codec = None;
    let mut observed = super::peer::VideoStats::default();
    while let Some((picture, reply)) = input.recv().await {
        if *state.borrow() != State::Connected {
            let _ = reply.send(Err(anyhow!("Video not connected")));
            continue;
        }
        let current = stream.stats(&pc).await;
        let key = current.requests != observed.requests || current.lost > observed.lost;
        observed = current;
        let result = async {
            let mut force = key
                && codec
                    .as_ref()
                    .is_some_and(|(_, _, size)| *size == picture.size);
            let bytes = loop {
                let frame = picture.clone();
                let previous = codec.take();
                let rate = log.rate.load(Relaxed);
                let (enc, bytes) = tokio::task::spawn_blocking(move || {
                    let mut enc = match previous {
                        Some((mut enc, old_rate, size)) if size == frame.size => {
                            if old_rate != rate {
                                change_rate(&mut enc, old_rate, rate)?;
                            }
                            enc
                        }
                        _ => encoder(rate)?,
                    };
                    let bytes = encode(&mut enc, &frame, force)?;
                    anyhow::Ok((enc, bytes))
                })
                .await
                .map_err(|_| anyhow!("Encoder stopped"))??;
                codec = Some((enc, rate, picture.size));
                if !bytes.is_empty() {
                    break bytes;
                }
                // OpenH264 may spend this frame's budget on the previous picture.
                // Keep its reference frames and only acknowledge a real transmission.
                log.skipped.fetch_add(1, Relaxed);
                sleep(Duration::from_millis(100)).await;
                force = true;
            };
            let ticks = last
                .as_ref()
                .map_or(9000, |s| (s.at.elapsed().as_secs_f64() * 90000.) as u32);
            // write_rtp only enqueues packets. Wait for the driver to account for the entire frame.
            let before = stream.stats(&pc).await.sent;
            let size = bytes.len();
            let count = stream.write(bytes, ticks.clamp(90, 90000)).await?;
            while stream.stats(&pc).await.sent < before + count {
                ensure!(*state.borrow() == State::Connected, "Video disconnected");
                sleep(Duration::from_millis(1)).await;
            }
            let sent = Sent {
                at: Instant::now(),
                epoch: picture.epoch,
            };
            log.pictures.fetch_add(1, Relaxed);
            log.size.store(size as u64, Relaxed);
            last = Some(sent);

            anyhow::Ok(sent)
        };
        let result = match timeout(Duration::from_secs(3), result).await {
            Ok(Ok(sent)) => Ok(sent),
            _ => Err(anyhow!("Picture transmission failed")),
        };
        let _ = reply.send(result);
    }
}

#[test]
#[ignore = "measure with optimized OpenH264"]
fn encode_desktop() -> Result<()> {
    let mut codec = encoder(crate::rate::START)?;
    let mut p = Picture {
        size: [1920, 1080],
        epoch: 1,
        pixels: vec![128; 1920 * 1080 * 3 / 2].into(),
    };
    let y = &mut Arc::make_mut(&mut p.pixels)[..1920 * 1080];
    for (i, v) in y.iter_mut().enumerate() {
        let (x, y) = (i % 1920, i / 1920);
        *v = if y % 24 < 14 && x % 10 < 7 && (x / 10 + y / 24) % 9 < 7 {
            36
        } else {
            224
        };
    }
    let start = Instant::now();
    encode(&mut codec, &p, false)?;
    eprintln!("1080p first frame {:?}", start.elapsed());
    let mut times = Vec::new();
    for n in 0..30 {
        Arc::make_mut(&mut p.pixels)[n * 1920 * 24..(n + 1) * 1920 * 24].fill(180);
        let start = Instant::now();
        let bytes = encode(&mut codec, &p, false)?;
        times.push(start.elapsed());
        assert!(!bytes.is_empty());
    }
    times.sort();
    eprintln!(
        "1080p changed row median {:?}, p95 {:?}",
        times[15], times[28]
    );
    Ok(())
}

/// A rate-control skip must leave the same encoder usable for the latest picture.
#[test]
fn a_busy_screen_can_recover_from_skips() -> Result<()> {
    let mut codec = encoder(crate::rate::START)?;
    let size = [1280u32, 720];
    let mut seed = 1u32;
    let mut skipped = 0;
    for n in 0..30 {
        let mut pixels = vec![128; 1280 * 720 * 3 / 2];
        for block in pixels[..1280 * 720].chunks_mut(8) {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            block.fill((seed >> 24) as u8);
        }
        let picture = Picture {
            size,
            epoch: 1,
            pixels: pixels.into(),
        };
        let mut bytes = encode(&mut codec, &picture, false)?;
        if bytes.is_empty() {
            skipped += 1;
            bytes = encode(&mut codec, &picture, true)?;
        }
        assert!(!bytes.is_empty(), "no recovery for picture {n}");
    }
    assert!(skipped > 0);
    Ok(())
}

#[test]
fn changing_rate_preserves_the_twenty_picture_keyframe_interval() -> Result<()> {
    use openh264_sys2::{ENCODER_OPTION_BITRATE, SBitrateInfo, SPATIAL_LAYER_0};
    let picture = Picture {
        size: [320, 240],
        epoch: 1,
        pixels: vec![128; 320 * 240 * 3 / 2].into(),
    };
    let mut rate = crate::rate::START;
    let mut codec = encoder(rate)?;
    for i in 0..=20 {
        let target = match i {
            4 => 500_000,
            10 => 5_000_000,
            _ => rate,
        };
        if target != rate {
            change_rate(&mut codec, rate, target)?;
            rate = target;
            let mut readback = SBitrateInfo {
                iLayer: SPATIAL_LAYER_0,
                iBitrate: 0,
            };
            // SAFETY: this option writes into the supplied layer's SBitrateInfo.
            let status = unsafe {
                codec
                    .raw_api()
                    .get_option(ENCODER_OPTION_BITRATE, (&raw mut readback).cast())
            };
            assert_eq!(status, 0);
            assert_eq!(readback.iBitrate as u32, target);
        }
        let packet = encode(&mut codec, &picture, false)?;
        assert!(!packet.is_empty());
        let idr = openh264::nal_units(&packet).any(|nal| nal[3] & 31 == 5);
        assert_eq!(idr, i % 20 == 0, "frame {i}");
    }
    Ok(())
}
