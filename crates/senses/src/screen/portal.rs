//! The portal describes logical rectangles. PipeWire supplies native pixels.
mod capture;
use super::*;
use crate::pixels;
use fast_image_resize::{
    FilterType, PixelType, ResizeAlg, ResizeOptions, Resizer,
    images::{Image, ImageRef},
};
use othersky_portal::Desktop as Grant;
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

#[derive(Clone, Default, PartialEq)]
struct Cursor {
    at: Option<[i32; 2]>,
    hot: [i32; 2],
    width: usize,
    bitmap: Arc<[u8]>,
}
#[derive(Clone, Default)]
struct Frame {
    size: [u32; 2],
    pixels: Arc<[u8]>,
    cursor: Cursor,
}
type Latest = Arc<Mutex<Frame>>;
pub struct Screen {
    grant: Arc<Grant>,
    latest: Latest,
    last: Option<Frame>,
    layout: Layout,
    resizer: Resizer,
    running: Arc<AtomicBool>,
}
impl Screen {
    pub fn open(grant: Arc<Grant>) -> Result<Self> {
        let latest = Latest::default();
        let running = Arc::new(AtomicBool::new(true));
        let mut screen = Self {
            layout: geometry(&grant, 1)?,
            grant: grant.clone(),
            latest: latest.clone(),
            last: None,
            resizer: Resizer::new(),
            running: running.clone(),
        };
        thread::Builder::new()
            .name("othersky-pipewire".into())
            .spawn(move || {
                let _ = capture::run(&grant, latest, &running);
                running.store(false, Ordering::Release);
            })?;
        let start = Instant::now();
        loop {
            screen.check()?;
            if !screen.latest.lock().unwrap().pixels.is_empty() {
                break;
            }
            if start.elapsed() >= Duration::from_secs(2)
                && screen.grant.metadata.load(Ordering::Acquire)
                && othersky_portal::draw_pointer()
            {
                return Err(othersky_portal::Failure::NoPicture.into());
            }
            ensure!(
                start.elapsed() < Duration::from_secs(10),
                "No PipeWire picture"
            );
            thread::sleep(Duration::from_millis(10));
        }
        screen.layout = geometry(&screen.grant, 1)?;
        Ok(screen)
    }
    fn check(&self) -> Result<()> {
        self.grant.check()?;
        ensure!(
            self.running.load(Ordering::Acquire),
            "PipeWire stream ended"
        );
        Ok(())
    }
}
impl Drop for Screen {
    fn drop(&mut self) {
        self.running.store(false, Ordering::Release)
    }
}
fn geometry(grant: &Grant, epoch: u64) -> Result<Layout> {
    let monitor = grant.monitor.lock().unwrap();
    let screen = othersky_core::Screen {
        id: monitor.id.clone(),
        name: monitor.id.clone(),
        desktop: monitor.rect,
    };
    layout(screen, epoch)
}
impl Backend for Screen {
    fn layout(&self) -> &Layout {
        &self.layout
    }
    fn take(&mut self) -> Result<Look> {
        let frame = self.latest.lock().unwrap().clone();
        if let Some(layout) = &self.grant.workspace {
            layout.check()?;
        }
        self.check()?;
        let screen = self.layout.screen.desktop;
        let last = self.last.as_ref();
        if self.grant.monitor.lock().unwrap().rect != screen
            || last.is_some_and(|last| last.size != frame.size)
        {
            self.last = None;
            self.layout = geometry(&self.grant, self.layout.epoch + 1)?;
            return Ok(Look::Moved(self.layout.clone()));
        }
        if last.is_some_and(|last| {
            Arc::ptr_eq(&last.pixels, &frame.pixels) && last.cursor == frame.cursor
        }) {
            return Ok(Look::Same);
        }
        let [width, height] = self.layout.size;
        let opts = ResizeOptions::new()
            .use_alpha(false)
            .resize_alg(ResizeAlg::Convolution(FilterType::CatmullRom));
        let [w, h] = frame.size;
        let mut pixels = frame.pixels.clone();
        if frame.cursor.at.is_some() && !frame.cursor.bitmap.is_empty() {
            paint(Arc::make_mut(&mut pixels), w as usize, &frame.cursor)
        }
        let src = ImageRef::new(w, h, &pixels, PixelType::U8x4)?;
        let mut image = Image::new(width, height, PixelType::U8x4);
        if let Some(layout) = &self.grant.workspace
            && layout.stream != screen
        {
            let [l, t, sw, sh] = layout.stream;
            ensure!([w, h] == [sw as u32, sh as u32], "Unexpected desktop size");
            let [x, y, sw, sh] = screen;
            let crop = fast_image_resize::images::CroppedImage::new(
                &src,
                (x - l) as u32,
                (y - t) as u32,
                sw as u32,
                sh as u32,
            )?;
            self.resizer.resize(&crop, &mut image, &opts)?;
        } else {
            self.resizer.resize(&src, &mut image, &opts)?;
        }
        self.last = Some(frame);
        Ok(Look::New(Picture {
            size: self.layout.size,
            epoch: self.layout.epoch,
            pixels: pixels::i420(image.buffer(), width as usize).into(),
        }))
    }
}
fn paint(frame: &mut [u8], width: usize, cursor: &Cursor) {
    let Some([x, y]) = cursor.at else { return };
    for (i, src) in cursor.bitmap.chunks_exact(4).enumerate() {
        let col = x as i64 - cursor.hot[0] as i64 + (i % cursor.width) as i64;
        let row = y as i64 - cursor.hot[1] as i64 + (i / cursor.width) as i64;
        if !(0..width as i64).contains(&col)
            || !(0..(frame.len() / 4 / width) as i64).contains(&row)
        {
            continue;
        }
        let offset = (row as usize * width + col as usize) * 4;
        for (d, s) in frame[offset..offset + 3].iter_mut().zip(src) {
            *d = s.saturating_add((u16::from(*d) * u16::from(255 - src[3]) / 255) as u8);
        }
    }
}
