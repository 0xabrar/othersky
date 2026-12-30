use super::*;
use anyhow::Context;
use openh264::{decoder::Decoder, formats::YUVSource};
use peer::Remote;
use rtc::{
    rtp::{codec::h264::H264Packet, packetizer::Depacketizer},
    rtp_transceiver::rtp_sender::RtpCodecKind,
};
use webrtc::media_stream::track_remote::TrackRemoteEvent;

fn picture(w: u32, h: u32, epoch: u64) -> Picture {
    let plane = (w * h) as usize;
    let mut pixels = vec![128; plane * 3 / 2];
    pixels[..plane / 2].fill(32);
    pixels[plane / 2..plane].fill(210);
    Picture {
        size: [w, h],
        epoch,
        pixels: pixels.into(),
    }
}

async fn packet(track: &Remote) -> Result<rtc::rtp::Packet> {
    loop {
        match track.poll().await {
            Some(TrackRemoteEvent::OnRtpPacket(p)) => return Ok(p),
            None | Some(TrackRemoteEvent::OnEnded) => return Err(anyhow!("Track ended")),
            _ => {}
        }
    }
}

async fn check_frame(track: &Remote, decoder: &mut Decoder, w: usize, h: usize) -> Result<()> {
    let mut depay = H264Packet::default();
    let mut frame = Vec::new();
    loop {
        let p = packet(track).await?;
        frame.extend_from_slice(&depay.depacketize(&p.payload)?);
        if p.header.marker {
            break;
        }
    }
    let decoded = decoder.decode(&frame)?.context("No image")?;
    assert_eq!(decoded.dimensions(), (w, h));
    let stride = decoded.strides().0;
    assert!(decoded.y()[stride * h / 4].abs_diff(32) < 8);
    assert!(decoded.y()[stride * (h * 3 / 4)].abs_diff(210) < 8);
    Ok(())
}

fn tone() -> audio::Block {
    std::array::from_fn(|i| ((i as f32 * std::f32::consts::TAU / 48.).sin() * 9000.) as i16)
}
fn audible(samples: &[i16]) -> bool {
    samples.iter().any(|s| s.unsigned_abs() > 4000)
}

#[derive(Clone, Copy, PartialEq)]
enum Case {
    Video,
    Fallback,
    Separate,
    Cycle,
}

async fn exercise(case: Case) -> Result<()> {
    let tcp = case == Case::Fallback;
    let (tx, mut rx) = mpsc::channel(32);
    let enabled = Arc::new(AtomicBool::new(true));
    let link = Link::with_monitor(tcp || case == Case::Separate, enabled.clone(), tx).await?;
    assert!(link.offer().contains("profile-level-id=42e01f"));
    assert!(link.offer().contains("useinbandfec=1"));
    assert!(link.picture(&picture(320, 240, 1)).await.is_err());
    let addr = vec!["127.0.0.1:0".into()];
    let (pc, events, mut tracks) =
        peer::connect(if tcp { vec![] } else { addr.clone() }, addr).await?;
    let dc = peer::channel(&pc).await?;
    let mut reply = Stream::add(&pc, Media::Voice).await?;
    let offer = link
        .offer()
        .split_inclusive('\n')
        .filter(|line| {
            !tcp || !(line.starts_with("a=candidate:")
                || line.contains("transport-cc")
                || line.contains("transport-wide-cc"))
        })
        .collect();
    pc.set_remote_description(RTCSessionDescription::offer(offer)?)
        .await?;
    pc.set_local_description(pc.create_answer(None).await?)
        .await?;
    let mut answer = events.description(&pc).await?;
    if tcp {
        // The second audio m-line is often declined by the service.
        answer = answer.replacen("a=recvonly", "a=inactive", 1);
        assert!(answer.contains("tcptype passive"));
        assert!(!answer.contains(" udp "));
    }
    let names = negotiated::names(&RTCSessionDescription::answer(answer.clone())?.unmarshal()?);
    for name in ["goog-remb", "nack", "nack pli"] {
        assert!(names.contains(name), "missing {name} in {names}");
    }
    for name in ["transport-cc", "transport-wide-cc"] {
        assert_eq!(names.contains(name), !tcp, "{names}");
    }
    let mut extra = RTCSessionDescription::answer(answer.clone())?.unmarshal()?;
    for (key, value) in [("rtcp-fb", "* private"), ("extmap", "3 private")] {
        extra.media_descriptions[0]
            .attributes
            .push(rtc::sdp::description::common::Attribute {
                key: key.into(),
                value: Some(value.into()),
            });
    }
    assert_eq!(names, negotiated::names(&extra));
    link.answer(&answer).await?;
    while !matches!(
        dc.poll().await.context("Channel ended")?,
        DataChannelEvent::OnOpen
    ) {}
    dc.send_text("session.created").await?;
    assert!(matches!(rx.recv().await, Some(FromLink::Open)));
    assert!(matches!(rx.recv().await,Some(FromLink::Text(s)) if s=="session.created"));
    link.send("accepted".into())?;
    loop {
        if let DataChannelEvent::OnMessage(msg) = dc.poll().await.context("Message lost")? {
            assert_eq!(msg.data.as_ref(), b"accepted");
            break;
        }
    }
    if case == Case::Separate {
        assert!(matches!(*link.route.borrow(), audio::Route::Separate));
        let a = tracks.recv().await.context("Missing first audio track")?;
        let b = tracks.recv().await.context("Missing second audio track")?;
        let (desktop, voice) = if a.track_id().await == "system-audio" {
            (a, b)
        } else {
            (b, a)
        };
        assert_eq!(desktop.track_id().await, "system-audio");
        assert_eq!(voice.track_id().await, "audio");
        for _ in 0..5 {
            link.computer_sound(&tone());
        }
        let mut computer = opus::Decoder::new(48000, opus::Channels::Mono)?;
        let mut mic = opus::Decoder::new(48000, opus::Channels::Mono)?;
        let mut pcm = [0; 960];
        loop {
            mic.decode(&packet(&voice).await?.payload, &mut pcm, false)?;
            assert!(!audible(&pcm));
            computer.decode(&packet(&desktop).await?.payload, &mut pcm, false)?;
            if audible(&pcm) {
                break;
            }
        }
    } else if tcp {
        assert!(matches!(*link.route.borrow(), audio::Route::MixPrimary));
        let track = tracks.recv().await.context("Missing voice fallback")?;
        let mut decoder = opus::Decoder::new(48000, opus::Channels::Mono)?;
        for _ in 0..5 {
            link.computer_sound(&tone());
        }
        let mut pcm = [0; 960];
        loop {
            let p = packet(&track).await?;
            decoder.decode(&p.payload, &mut pcm, false)?;
            if audible(&pcm) {
                break;
            }
        }
        // After sharing stops, an unvoiced signal must still reach the peer.
        enabled.store(false, Relaxed);
        let mut heard = false;
        for _ in 0..12 {
            let quiet = tone().map(|v| v / 18);
            link.voice(&quiet);
            let p = packet(&track).await?;
            decoder.decode(&p.payload, &mut pcm, false)?;
            let peak = pcm.iter().map(|s| s.unsigned_abs()).max().unwrap();
            heard |= (250..850).contains(&peak);
        }
        assert!(heard);
    } else {
        let p = picture(320, 240, 2);
        let sent = link.picture(&p).await?;
        assert_eq!(sent.epoch, 2);
        assert!(link.picture(&p).await?.at > sent.at);
        let a = tracks.recv().await.context("No first track")?;
        let b = tracks.recv().await.context("No second track")?;
        let (video, audio) = if a.kind().await == RtpCodecKind::Video {
            (a, b)
        } else {
            (b, a)
        };
        let mut decoder = Decoder::new()?;
        check_frame(&video, &mut decoder, 320, 240).await?;
        check_frame(&video, &mut decoder, 320, 240).await?;
        link.picture(&picture(640, 360, 3)).await?;
        check_frame(&video, &mut decoder, 640, 360).await?;
        use rtc::rtcp::payload_feedbacks::picture_loss_indication::PictureLossIndication;
        let ssrc = video.ssrcs().await[0];
        video
            .write_rtcp(vec![Box::new(PictureLossIndication {
                sender_ssrc: 1,
                media_ssrc: ssrc,
            })])
            .await?;
        // The next capture must stand alone after a PLI.
        tokio::time::sleep(Duration::from_millis(100)).await;
        link.picture(&picture(640, 360, 3)).await?;
        check_frame(&video, &mut Decoder::new()?, 640, 360).await?;
        timeout(Duration::from_secs(1), async {
            while link.log.estimate.lock().unwrap().is_none() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .context("No matched TWCC feedback from the loopback peer")?;
        let mut opus = opus::Decoder::new(48000, opus::Channels::Mono)?;
        for _ in 0..5 {
            link.voice(&tone());
        }
        let mut block = [0; 960];
        loop {
            let p = packet(&audio).await?;
            assert_eq!(opus.decode(&p.payload, &mut block, false)?, 960);
            if audible(&block) {
                break;
            }
        }
        let mut encoder = opus::Encoder::new(48000, opus::Channels::Mono, opus::Application::Voip)?;
        for _ in 0..3 {
            reply
                .write(encoder.encode_vec(&tone(), 1500)?.into(), 960)
                .await?;
        }
        assert!(
            matches!(rx.recv().await,Some(FromLink::Sound(pcm)) if pcm.len()==960&&audible(&pcm))
        );
    }
    if case == Case::Separate {
        link.send("last result".into())?;
        timeout(Duration::from_millis(400), link.close()).await?;
        loop {
            if let DataChannelEvent::OnMessage(msg) =
                dc.poll().await.context("Final result lost")?
            {
                assert_eq!(msg.data.as_ref(), b"last result");
                break;
            }
        }
    } else {
        drop(pc);
        timeout(Duration::from_millis(400), link.close()).await?;
    }
    Ok(())
}

#[tokio::test]
async fn loopback() -> Result<()> {
    timeout(Duration::from_secs(8), exercise(Case::Video)).await?
}
#[tokio::test]
async fn separate_computer_audio() -> Result<()> {
    timeout(Duration::from_secs(5), exercise(Case::Separate)).await?
}
#[tokio::test]
async fn passive_tcp_only() -> Result<()> {
    timeout(Duration::from_secs(8), exercise(Case::Fallback)).await?
}

#[test]
#[ignore = "measure RSS in isolation"]
fn connected_cycles() -> Result<()> {
    // Keep a fixed worker count so that adding an allocator arena mid-run cannot hide the trend.
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .max_blocking_threads(1)
        .build()?
        .block_on(measure_cycles())
}

async fn measure_cycles() -> Result<()> {
    fn rss() -> Result<usize> {
        let status = std::fs::read_to_string("/proc/self/status")?;
        let kb = status
            .lines()
            .find_map(|line| line.strip_prefix("VmRSS:"))
            .and_then(|v| v.split_whitespace().next())
            .context("Missing RSS measurement")?;
        Ok(kb.parse()?)
    }
    // A sample can include an encoder that is still being destroyed on a blocking thread.
    // Compare five-session medians 50 sessions apart.
    let mut samples = [0; 60];
    let mut files = 0;
    for (i, sample) in samples.iter_mut().enumerate() {
        timeout(Duration::from_secs(5), exercise(Case::Cycle)).await??;
        *sample = rss()?;
        if i == 9 {
            files = std::fs::read_dir("/proc/self/fd")?.count();
        }
    }
    let median = |mut values: [usize; 5]| {
        values.sort_unstable();
        values[2]
    };
    let baseline = median(samples[5..10].try_into()?);
    let end = median(samples[55..60].try_into()?);
    let after = std::fs::read_dir("/proc/self/fd")?.count();
    eprintln!("50 cycles RSS {baseline} -> {end} KiB, descriptors {files} -> {after}");
    assert!(end < baseline + 8192);
    assert!(after <= files + 2);
    Ok(())
}

#[tokio::test]
async fn abandoned_offer() -> Result<()> {
    let (tx, mut rx) = mpsc::channel(1);
    let link = Link::new(true, tx).await?;
    assert_eq!(link.offer().matches("m=audio ").count(), 2);
    assert!(
        !link
            .answer("private")
            .await
            .unwrap_err()
            .to_string()
            .contains("private")
    );
    drop(link);
    assert!(
        timeout(Duration::from_millis(400), rx.recv())
            .await?
            .is_none()
    );
    Ok(())
}

#[tokio::test]
async fn media_stops_before_the_final_result_drains() -> Result<()> {
    let (tx, _rx) = mpsc::channel(1);
    let mut link = Link::new(false, tx).await?;
    let audio = link.desktop.clone();
    let screen = link.pictures.clone();
    // Model a peer that hasn't acknowledged our last command result.
    let (ack, wait) = tokio::sync::oneshot::channel();
    link.drained = wait;
    let closing = tokio::spawn(link.close());
    timeout(Duration::from_millis(50), async {
        audio.closed().await;
        screen.closed().await;
    })
    .await?;
    assert!(!closing.is_finished());
    ack.send(()).unwrap();
    closing.await?;
    Ok(())
}
