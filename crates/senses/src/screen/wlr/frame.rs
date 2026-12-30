use anyhow::{Context, Result, ensure};
use othersky_wlr::{
    Display, Monitor,
    copy::zwlr_screencopy_frame_v1 as wlr,
    dispatch_until,
    ext::{
        ext_image_copy_capture_frame_v1 as ext, ext_image_copy_capture_manager_v1::Options,
        ext_image_copy_capture_session_v1 as session,
    },
    wl::{
        Connection, Dispatch, QueueHandle, WEnum, delegate_noop,
        protocol::{wl_buffer::WlBuffer, wl_shm::Format, wl_shm_pool::WlShmPool},
    },
};
use rustix::fs::{MemfdFlags, memfd_create};
use std::{
    fs::File,
    os::{fd::AsFd, unix::fs::FileExt},
};

#[derive(Default)]
struct Frame {
    width: u32,
    height: u32,
    stride: u32,
    format: Option<Format>,
    transform: u32,
    invert: bool,
    configured: bool,
    ready: bool,
    failed: bool,
}

impl Dispatch<session::ExtImageCopyCaptureSessionV1, ()> for Frame {
    fn event(
        s: &mut Self,
        _: &session::ExtImageCopyCaptureSessionV1,
        e: session::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match e {
            session::Event::BufferSize { width, height } => {
                if s.configured {
                    s.failed = true;
                    return;
                }
                s.width = width;
                s.height = height;
            }
            session::Event::ShmFormat {
                format: WEnum::Value(f),
            } if bytes(f).is_some() => {
                s.format.get_or_insert(f);
            }
            session::Event::Done => s.configured = true,
            session::Event::Stopped => s.failed = true,
            _ => {}
        }
    }
}
impl Dispatch<ext::ExtImageCopyCaptureFrameV1, ()> for Frame {
    fn event(
        s: &mut Self,
        _: &ext::ExtImageCopyCaptureFrameV1,
        e: ext::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match e {
            ext::Event::Transform { transform } => s.transform = transform.into(),
            ext::Event::Ready => s.ready = true,
            ext::Event::Failed { .. } => s.failed = true,
            _ => {}
        }
    }
}
impl Dispatch<wlr::ZwlrScreencopyFrameV1, ()> for Frame {
    fn event(
        s: &mut Self,
        p: &wlr::ZwlrScreencopyFrameV1,
        e: wlr::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use othersky_wlr::wl::Proxy;
        match e {
            wlr::Event::Buffer {
                format: WEnum::Value(f),
                width,
                height,
                stride,
            } => {
                s.width = width;
                s.height = height;
                s.stride = stride;
                s.format = Some(f);
                s.configured = p.version() < 3;
            }
            wlr::Event::BufferDone => s.configured = true,
            wlr::Event::Flags {
                flags: WEnum::Value(flags),
            } => s.invert = flags.contains(wlr::Flags::YInvert),
            wlr::Event::Ready { .. } => s.ready = true,
            wlr::Event::Failed => s.failed = true,
            _ => {}
        }
    }
}
delegate_noop!(Frame: ignore WlShmPool);
delegate_noop!(Frame: ignore WlBuffer);

fn bytes(f: Format) -> Option<u32> {
    use Format::*;
    match f {
        Xrgb8888 | Argb8888 | Xbgr8888 | Abgr8888 | Xrgb2101010 | Argb2101010 | Xbgr2101010
        | Abgr2101010 => Some(4),
        Rgb888 | Bgr888 => Some(3),
        Rgb565 | Bgr565 => Some(2),
        _ => None,
    }
}
fn pixel(data: &[u8], f: Format) -> [u8; 4] {
    use Format::*;
    let [mut b, g, mut r] = match f {
        Rgb565 | Bgr565 => {
            let v = u16::from_le_bytes([data[0], data[1]]);
            [
                ((v & 31) * 255 / 31) as u8,
                (((v >> 5) & 63) * 255 / 63) as u8,
                ((v >> 11) * 255 / 31) as u8,
            ]
        }
        Xrgb2101010 | Argb2101010 | Xbgr2101010 | Abgr2101010 => {
            let v = u32::from_le_bytes(data[..4].try_into().unwrap());
            [(v >> 2) as u8, (v >> 12) as u8, (v >> 22) as u8]
        }
        _ => [data[0], data[1], data[2]],
    };
    if matches!(
        f,
        Xbgr8888 | Abgr8888 | Xbgr2101010 | Abgr2101010 | Bgr565 | Bgr888
    ) {
        std::mem::swap(&mut b, &mut r)
    }
    [b, g, r, 255]
}

// Map an upright pixel back to the supplied buffer, before its optional row inversion.
fn source(t: u32, x: u32, y: u32, w: u32, h: u32) -> [u32; 2] {
    let [a, b] = match t % 4 {
        0 => [x, y],
        1 => [w - 1 - y, x],
        2 => [w - 1 - x, h - 1 - y],
        _ => [y, h - 1 - x],
    };
    [if t >= 4 { w - 1 - a } else { a }, b]
}

impl Frame {
    fn paint(&self, data: &[u8], canvas: &mut [u8], [pw, ph]: [u32; 2]) {
        let (w, h) = (self.width, self.height);
        let [ow, oh] = if self.transform % 2 == 1 {
            [h, w]
        } else {
            [w, h]
        };
        let f = self.format.unwrap();
        let bpp = bytes(f).unwrap();
        for y in 0..ph {
            let row = (y * pw) as usize * 4;
            let sy = ((2 * y + 1) as u64 * oh as u64 / (2 * ph) as u64) as u32;
            for x in 0..pw {
                let sx = ((2 * x + 1) as u64 * ow as u64 / (2 * pw) as u64) as u32;
                let [u, v] = source(self.transform, sx, sy, w, h);
                let offset = (if self.invert { h - 1 - v } else { v }) * self.stride + u * bpp;
                let start = row + x as usize * 4;
                canvas[start..start + 4].copy_from_slice(&pixel(&data[offset as usize..], f));
            }
        }
    }
}

pub(super) fn capture(
    d: &Display,
    protocol: super::Protocol,
    m: &Monitor,
    canvas: &mut [u8],
    size: [u32; 2],
    startup: Option<(std::time::Instant, &tokio_util::sync::CancellationToken)>,
) -> Result<()> {
    let mut queue = d.conn.new_event_queue::<Frame>();
    let q = &queue.handle();
    let output = d.output(m.global).context("Output removed")?;
    let shm = d.state.shm.as_ref().context("No shared memory")?;
    let mut s = Frame::default();
    // A fresh session guarantees a first frame even when the screen is still.
    let mut session = None;
    let mut legacy = None;
    if protocol == super::Protocol::Ext {
        let sources = d.state.sources.as_ref().context("Missing image source")?;
        let cap = d.state.capture.as_ref().context("Missing image capture")?;
        let source = sources.create_source(output, &d.handle(), ());
        session = Some(cap.create_session(&source, Options::PaintCursors, q, ()));
        source.destroy();
    } else {
        s.transform = m.transform;
        legacy = Some(
            d.state
                .copy
                .as_ref()
                .context("No screen capture protocol")?
                .capture_output(1, output, q, ()),
        );
    }
    let result = (|| {
        dispatch_until(&mut queue, &mut s, |f| f.configured || f.failed)?;
        ensure!(!s.failed, "Capture refused");
        let format = s.format.context("No shared memory format")?;
        let bpp = bytes(format).context("Unsupported screen format")?;
        ensure!(
            (1..=65536).contains(&s.width) && (1..=65536).contains(&s.height),
            "Invalid frame size"
        );
        if session.is_some() {
            s.stride = s.width * bpp;
        }
        let len = u64::from(s.stride) * u64::from(s.height);
        ensure!(
            s.stride >= s.width * bpp && len <= 512 * 1024 * 1024,
            "Invalid screen stride"
        );
        let file = File::from(memfd_create("othersky-frame", MemfdFlags::CLOEXEC)?);
        file.set_len(len)?;
        let pool = shm.create_pool(file.as_fd(), len as i32, q, ());
        let buffer = pool.create_buffer(
            0,
            s.width as i32,
            s.height as i32,
            s.stride as i32,
            format,
            q,
            (),
        );
        pool.destroy();
        let frame = session.as_ref().map(|session| session.create_frame(q, ()));
        if let Some(f) = &frame {
            f.attach_buffer(&buffer);
            f.damage_buffer(0, 0, s.width as i32, s.height as i32);
            f.capture();
        } else if let Some(f) = &legacy {
            f.copy(&buffer)
        }
        let done = |f: &Frame| f.ready || f.failed;
        let ready = if let Some((end, stop)) = startup {
            othersky_wlr::dispatch_until_deadline(&mut queue, &mut s, done, end, || {
                stop.is_cancelled()
            })
        } else {
            dispatch_until(&mut queue, &mut s, done)
        };
        if let Some(f) = frame {
            f.destroy()
        }
        buffer.destroy();
        ready?;
        ensure!(
            s.ready && !s.failed && s.transform < 8,
            "Screen capture failed"
        );
        if startup.is_some() {
            return Ok(());
        }
        let mut data = vec![0; len as usize];
        file.read_exact_at(&mut data, 0)?;
        s.paint(&data, canvas, size);
        Ok(())
    })();
    if let Some(session) = session {
        session.destroy()
    }
    if let Some(frame) = legacy {
        frame.destroy()
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn corners_and_rows() {
        let expected = [
            [1, 2, 3, 4, 5, 6],
            [3, 6, 2, 5, 1, 4],
            [6, 5, 4, 3, 2, 1],
            [4, 1, 5, 2, 6, 3],
            [3, 2, 1, 6, 5, 4],
            [1, 4, 2, 5, 3, 6],
            [4, 5, 6, 1, 2, 3],
            [6, 3, 5, 2, 4, 1],
        ];
        for transform in 0..8 {
            for invert in [false, true] {
                let f = Frame {
                    width: 3,
                    height: 2,
                    stride: 16,
                    format: Some(Format::Xrgb8888),
                    transform,
                    invert,
                    ..Default::default()
                };
                let mut data = [0u8; 32];
                for y in 0..2 {
                    for x in 0..3 {
                        data[(if invert { 1 - y } else { y }) * 16 + x * 4] = (y * 3 + x + 1) as u8;
                    }
                }
                let mut dst = [0; 24];
                let (w, h) = if transform % 2 == 1 { (2, 3) } else { (3, 2) };
                f.paint(&data, &mut dst, [w, h]);
                assert_eq!(
                    dst.iter().step_by(4).copied().collect::<Vec<_>>(),
                    expected[transform as usize]
                );
            }
        }
    }
    #[test]
    fn colors() {
        assert_eq!(pixel(&[1, 2, 3, 0], Format::Abgr8888), [3, 2, 1, 255]);
        assert_eq!(pixel(&[0, 248], Format::Rgb565), [0, 0, 255, 255]);
        assert_eq!(
            pixel(&(1023u32 << 20).to_le_bytes(), Format::Xbgr2101010),
            [255, 0, 0, 255]
        );
    }
}
