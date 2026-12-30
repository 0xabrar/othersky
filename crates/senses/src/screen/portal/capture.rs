use super::*;
use pipewire::{
    self as pw,
    spa::{
        self,
        param::{
            ParamType,
            format::{FormatProperties as Prop, MediaSubtype, MediaType},
            video::{VideoFormat as F, VideoInfoRaw},
        },
        pod::{Pod, Property, Value, serialize::PodSerializer},
        sys,
        utils::{Choice, ChoiceEnum, ChoiceFlags, Id, Rectangle, SpaTypes},
    },
    stream::{Stream, StreamBox, StreamFlags, StreamState},
};
use std::mem::size_of;

fn encode(object: spa::pod::Object) -> Result<Vec<u8>> {
    Ok(
        PodSerializer::serialize(std::io::Cursor::new(vec![]), &Value::Object(object))
            .map_err(|_| anyhow::anyhow!("PipeWire parameters"))?
            .0
            .into_inner(),
    )
}
fn format() -> Result<Vec<u8>> {
    encode(spa::pod::object!(
        SpaTypes::ObjectParamFormat,
        ParamType::EnumFormat,
        spa::pod::property!(Prop::MediaType, Id, MediaType::Video),
        spa::pod::property!(Prop::MediaSubtype, Id, MediaSubtype::Raw),
        spa::pod::property!(
            Prop::VideoFormat,
            Choice,
            Enum,
            Id,
            F::BGRx,
            F::BGRx,
            F::BGRA,
            F::RGBx,
            F::RGBA
        ),
        spa::pod::property!(
            Prop::VideoSize,
            Choice,
            Range,
            Rectangle,
            Rectangle {
                width: 1920,
                height: 1080
            },
            Rectangle {
                width: 2,
                height: 2
            },
            Rectangle {
                width: 32768,
                height: 32768
            }
        )
    ))
}
fn negotiate(stream: &Stream, param: &Pod) -> Result<VideoInfoRaw> {
    let mut info = VideoInfoRaw::default();
    info.parse(param)
        .map_err(|_| anyhow::anyhow!("Bad PipeWire format"))?;
    ensure!(
        matches!(info.format(), F::BGRx | F::BGRA | F::RGBx | F::RGBA),
        "Unsupported PipeWire format"
    );
    let header = (size_of::<sys::spa_meta_cursor>() + size_of::<sys::spa_meta_bitmap>()) as i32;
    let meta = encode(spa::pod::object!(
        SpaTypes::ObjectParamMeta,
        ParamType::Meta,
        Property::new(
            sys::SPA_PARAM_META_type,
            Value::Id(Id(sys::SPA_META_Cursor))
        ),
        Property::new(
            sys::SPA_PARAM_META_size,
            Value::Choice(spa::pod::ChoiceValue::Int(Choice(
                ChoiceFlags::empty(),
                ChoiceEnum::Range {
                    default: header + 64 * 64 * 4,
                    min: header,
                    max: header + 512 * 512 * 4,
                },
            )))
        )
    ))?;
    let buffers = encode(spa::pod::object!(
        SpaTypes::ObjectParamBuffers,
        ParamType::Buffers,
        Property::new(
            sys::SPA_PARAM_BUFFERS_dataType,
            Value::Int((1 << sys::SPA_DATA_MemFd) | (1 << sys::SPA_DATA_MemPtr))
        )
    ))?;
    stream.update_params(&mut [
        Pod::from_bytes(&meta).context("Cursor parameters")?,
        Pod::from_bytes(&buffers).context("Buffer parameters")?,
    ])?;
    Ok(info)
}
pub(super) fn run(grant: &Arc<Grant>, latest: Latest, running: &Arc<AtomicBool>) -> Result<()> {
    pw::init();
    let main = pw::main_loop::MainLoopRc::new(None)?;
    let context = pw::context::ContextRc::new(&main, None)?;
    let fd = grant
        .video
        .lock()
        .unwrap()
        .take()
        .context("Screen already open")?;
    let core = context.connect_fd_rc(fd, None)?;
    let format = format()?;
    let source = grant.monitor.lock().unwrap().node;
    // Mutter can remove the source without closing the Remote Desktop session.
    // The consumer stream may stay paused indefinitely with the last picture.
    let registry = core.get_registry_rc()?;
    let sharing = grant.clone();
    let _listener = registry
        .add_listener_local()
        .global_remove(move |id| {
            if id == source {
                sharing.screen_removed();
            }
        })
        .register();
    let stream = StreamBox::new(
        &core,
        "othersky",
        pw::properties::properties! {*pw::keys::MEDIA_TYPE=>"Video",*pw::keys::MEDIA_CATEGORY=>"Capture",*pw::keys::MEDIA_ROLE=>"Screen"},
    )?;
    let alive = running.clone();
    let valid = running.clone();
    let active = running.clone();
    let shared = grant.clone();
    let _frames = stream
        .add_local_listener_with_user_data(None)
        .state_changed(move |_, _, old, new| {
            if matches!(new, StreamState::Error(_))
                || matches!(new, StreamState::Unconnected)
                    && !matches!(old, StreamState::Unconnected)
            {
                alive.store(false, Ordering::Release)
            }
        })
        .param_changed(move |s, info, id, p| {
            if id == ParamType::Format.as_raw() {
                *info = p.and_then(|p| negotiate(s, p).ok());
                if p.is_some() && info.is_none() {
                    valid.store(false, Ordering::Release)
                }
            }
        })
        .process(move |s, info| {
            let Some(info) = info else { return };
            // Read the actual metadata allocation size before following either bitmap offset.
            unsafe {
                let raw = s.dequeue_raw_buffer();
                if raw.is_null() {
                    return;
                }
                let result = (*raw)
                    .buffer
                    .as_ref()
                    .context("Missing PipeWire buffer")
                    .and_then(|buf| read(buf, info, &latest, &shared));
                s.queue_raw_buffer(raw);
                if result.is_err() {
                    active.store(false, Ordering::Release)
                }
            }
        })
        .register()?;
    stream.connect(
        spa::utils::Direction::Input,
        Some(source),
        StreamFlags::AUTOCONNECT | StreamFlags::MAP_BUFFERS,
        &mut [Pod::from_bytes(&format).context("Video parameters")?],
    )?;
    while running.load(Ordering::Acquire) && grant.check().is_ok() {
        main.loop_()
            .iterate(pw::loop_::Timeout::Finite(Duration::from_millis(40)));
    }
    Ok(())
}

fn rows(data: &[u8], size: [u32; 2], stride: i32, format: F) -> Result<Vec<u8>> {
    let [w, h] = size.map(|n| n as usize);
    let step = stride.unsigned_abs() as usize;
    ensure!(
        w > 0
            && h > 0
            && w <= 32768
            && h <= 32768
            && w * h <= 128 * 1024 * 1024
            && step >= w * 4
            && (h - 1) * step + w * 4 <= data.len(),
        "Invalid video stride"
    );
    let mut out = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        let start = if stride < 0 { h - 1 - y } else { y } * step;
        out.extend_from_slice(&data[start..start + w * 4]);
    }
    if matches!(format, F::RGBx | F::RGBA) {
        for px in out.chunks_exact_mut(4) {
            px.swap(0, 2)
        }
    }
    Ok(out)
}
fn logical([x, y, w, h]: [i32; 4], size: [u32; 2], at: [i32; 2]) -> [f32; 2] {
    [
        x as f32 + at[0] as f32 * w as f32 / size[0] as f32,
        y as f32 + at[1] as f32 * h as f32 / size[1] as f32,
    ]
    .map(f32::round)
}
// The stream owns all these pointers until the caller queues this buffer again.
unsafe fn read(
    buf: &sys::spa_buffer,
    info: &VideoInfoRaw,
    latest: &Latest,
    grant: &Grant,
) -> Result<()> {
    let size = [info.size().width, info.size().height];
    ensure!(!size.contains(&0), "Empty stream");
    let mut frame = latest.lock().unwrap().clone();
    if buf.n_metas > 0 && !buf.metas.is_null() {
        for meta in unsafe { std::slice::from_raw_parts(buf.metas, buf.n_metas as usize) } {
            if meta.type_ != sys::SPA_META_Cursor || meta.data.is_null() {
                continue;
            }
            let bytes =
                unsafe { std::slice::from_raw_parts(meta.data.cast::<u8>(), meta.size as usize) };
            cursor(bytes, &mut frame.cursor)?;
            grant.metadata.store(true, Ordering::Release);
            let rect = grant
                .workspace
                .as_ref()
                .map_or_else(|| grant.monitor.lock().unwrap().rect, |w| w.stream);
            let mut pointer = grant.pointer.lock().unwrap();
            if let Some(at) = frame.cursor.at {
                *pointer = Some(logical(rect, size, at));
            } else if pointer.is_some_and(|[x, y]| {
                x >= rect[0] as f32
                    && y >= rect[1] as f32
                    && x < (rect[0] + rect[2]) as f32
                    && y < (rect[1] + rect[3]) as f32
            }) {
                *pointer = None
            }
        }
    }
    if buf.n_datas > 0 {
        ensure!(buf.n_datas == 1, "Unexpected video planes");
        let data = unsafe { buf.datas.as_ref() }.context("Missing plane")?;
        let chunk = unsafe { data.chunk.as_ref() }.context("Missing video chunk")?;
        if chunk.size > 0 && chunk.flags & sys::SPA_CHUNK_FLAG_CORRUPTED as i32 == 0 {
            ensure!(
                matches!(data.type_, sys::SPA_DATA_MemFd | sys::SPA_DATA_MemPtr)
                    && !data.data.is_null()
                    && data.maxsize > 0,
                "Expected mapped video"
            );
            let start = (chunk.offset % data.maxsize) as usize;
            let end = start + chunk.size as usize;
            ensure!(end <= data.maxsize as usize, "Video outside plane");
            let bytes = unsafe {
                std::slice::from_raw_parts(data.data.cast::<u8>().add(start), end - start)
            };
            let pixels = rows(bytes, size, chunk.stride, info.format())?;
            if frame.pixels.as_ref() != pixels {
                frame.pixels = pixels.into()
            }
            frame.size = size;
        }
    }
    *latest.lock().unwrap() = frame;
    Ok(())
}
fn cursor(bytes: &[u8], cursor: &mut Cursor) -> Result<()> {
    ensure!(
        bytes.len() >= size_of::<sys::spa_meta_cursor>(),
        "Short cursor"
    );
    let c = unsafe {
        bytes
            .as_ptr()
            .cast::<sys::spa_meta_cursor>()
            .read_unaligned()
    };
    if c.id == 0 {
        cursor.at = None;
        return Ok(());
    }
    cursor.at = Some([c.position.x, c.position.y]);
    if c.bitmap_offset == 0 {
        return Ok(());
    }
    let data = bytes
        .get(c.bitmap_offset as usize..)
        .context("Cursor offset")?;
    ensure!(
        data.len() >= size_of::<sys::spa_meta_bitmap>(),
        "Short bitmap"
    );
    let b = unsafe {
        data.as_ptr()
            .cast::<sys::spa_meta_bitmap>()
            .read_unaligned()
    };
    let format = F::from_raw(b.format);
    if b.offset == 0 || !matches!(format, F::RGBA | F::BGRA) {
        cursor.bitmap = Arc::default();
        return Ok(());
    }
    cursor.hot = [c.hotspot.x, c.hotspot.y];
    cursor.width = b.size.width as usize;
    cursor.bitmap = rows(
        data.get(b.offset as usize..).context("Bitmap offset")?,
        [b.size.width, b.size.height],
        b.stride,
        format,
    )?
    .into();
    Ok(())
}

#[test]
fn padded_rows_and_scale() {
    let data = [1, 2, 3, 4, 0, 0, 0, 0, 5, 6, 7, 8];
    assert_eq!(
        rows(&data, [1, 2], -8, F::RGBA).unwrap(),
        [7, 6, 5, 8, 3, 2, 1, 4]
    );
    assert!(rows(&data, [1, 2], 3, F::BGRA).is_err());
    assert!(rows(&data[..11], [1, 2], 8, F::BGRA).is_err());
    assert_eq!(
        logical([-1600, 40, 1600, 900], [2400, 1350], [1200, 675]),
        [-800., 490.]
    );
}
