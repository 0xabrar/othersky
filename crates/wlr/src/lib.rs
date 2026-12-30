//! Each worker owns its connection. Both see the same logical output space.
use anyhow::{Result, ensure};
use copy::zwlr_screencopy_manager_v1::ZwlrScreencopyManagerV1 as Copy;
use ext::ext_image_copy_capture_cursor_session_v1::{
    self as cursor, ExtImageCopyCaptureCursorSessionV1 as Watch,
};
use keyboard::zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1 as Keys;
use pointer::zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1 as Pointers;
pub use wayland_client as wl;
pub use wayland_protocols::ext::{
    image_capture_source::v1::client::{
        ext_image_capture_source_v1::ExtImageCaptureSourceV1 as Source,
        ext_output_image_capture_source_manager_v1::ExtOutputImageCaptureSourceManagerV1 as Sources,
    },
    image_copy_capture::v1::client::{
        self as ext, ext_image_copy_capture_manager_v1::ExtImageCopyCaptureManagerV1 as Capture,
    },
};
use wayland_protocols::xdg::xdg_output::zv1::client::{
    zxdg_output_manager_v1::ZxdgOutputManagerV1 as Logical,
    zxdg_output_v1::{self as xdg, ZxdgOutputV1},
};
pub use wayland_protocols_misc::zwp_virtual_keyboard_v1::client as keyboard;
use wayland_protocols_plasma::output_order::v1::client::kde_output_order_v1::{
    self as order, KdeOutputOrderV1,
};
pub use wayland_protocols_wlr::{
    screencopy::v1::client as copy, virtual_pointer::v1::client as pointer,
};
use wl::{
    Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum, delegate_noop,
    protocol::{
        wl_output::{self as output, WlOutput},
        wl_pointer::WlPointer,
        wl_registry::{self as registry, WlRegistry},
        wl_seat::{self, WlSeat},
        wl_shm::WlShm,
    },
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Monitor {
    pub global: u32,
    pub name: String,
    pub rect: [i32; 4],
    pub mode: [i32; 2],
    pub scale: i32,
    pub transform: u32,
}
impl Monitor {
    pub fn contains(&self, [x, y]: [i32; 2]) -> bool {
        let [l, t, w, h] = self.rect;
        x >= l && x < l + w && y >= t && y < t + h
    }
    pub fn pixels(&self) -> [i32; 2] {
        if self.transform % 2 == 1 {
            [self.mode[1], self.mode[0]]
        } else {
            self.mode
        }
    }
    fn cursor(&self, at: [i32; 2]) -> [i32; 2] {
        let size = self.pixels();
        std::array::from_fn(|i| {
            self.rect[i]
                + (f64::from(at[i]) * f64::from(self.rect[i + 2]) / f64::from(size[i].max(1)))
                    .round() as i32
        })
    }
}

struct Output {
    info: Monitor,
    proxy: WlOutput,
    logical: Option<ZxdgOutputV1>,
    position: bool,
    size: bool,
    watch: Option<Watch>,
    cursor: Option<[i32; 2]>,
}
impl Output {
    fn monitor(&self) -> Monitor {
        let mut m = self.info.clone();
        if !self.size {
            let [w, h] = m.pixels().map(|v| v / m.scale);
            m.rect[2..].copy_from_slice(&[w, h]);
        }
        m
    }
}
#[derive(Default)]
pub struct State {
    outputs: Vec<Output>,
    order: Option<KdeOutputOrderV1>,
    pending_primary: Option<String>,
    pub primary: Option<String>,
    logical: Option<Logical>,
    pub shm: Option<WlShm>,
    pub sources: Option<Sources>,
    pub capture: Option<Capture>,
    pub copy: Option<Copy>,
    pub pointers: Option<Pointers>,
    pub keys: Option<Keys>,
    pub seat: Option<WlSeat>,
    can_point: bool,
    pointer: Option<WlPointer>,
}
pub struct Display {
    pub conn: Connection,
    queue: EventQueue<State>,
    pub state: State,
}
impl Display {
    pub fn open() -> Result<Self> {
        Self::connect(Connection::connect_to_env()?)
    }
    pub fn connect(conn: Connection) -> Result<Self> {
        let queue = conn.new_event_queue();
        conn.display().get_registry(&queue.handle(), ());
        let mut display = Self {
            conn,
            queue,
            state: State::default(),
        };
        display.sync()?;
        ensure!(!display.monitors().is_empty(), "No active Wayland output");
        Ok(display)
    }
    pub fn sync(&mut self) -> Result<()> {
        self.barrier()?;
        let q = &self.queue.handle();
        let s = &mut self.state;
        let mut changed = false;
        for o in &mut s.outputs {
            if o.info.mode == [0; 2] {
                changed = true;
            }
            if let Some(manager) = &s.logical
                && o.logical.is_none()
            {
                o.logical = Some(manager.get_xdg_output(&o.proxy, q, o.info.global));
                changed = true;
            }
            if let (Some(p), Some(sources), Some(cap)) = (&s.pointer, &s.sources, &s.capture)
                && o.watch.is_none()
            {
                let source = sources.create_source(&o.proxy, q, ());
                o.watch = Some(cap.create_pointer_cursor_session(&source, p, q, o.info.global));
                source.destroy();
                changed = true;
            }
        }
        if changed {
            self.barrier()?;
        }
        Ok(())
    }
    pub fn monitors(&self) -> Vec<Monitor> {
        self.state
            .outputs
            .iter()
            .filter_map(|o| {
                let m = o.monitor();
                (m.rect[2] > 0 && m.rect[3] > 0).then_some(m)
            })
            .collect()
    }
    pub fn output(&self, id: u32) -> Option<&WlOutput> {
        self.state
            .outputs
            .iter()
            .find(|o| o.info.global == id)
            .map(|o| &o.proxy)
    }
    pub fn watch(&mut self) -> Result<()> {
        let s = &mut self.state;
        if s.can_point
            && s.sources.is_some()
            && s.capture.is_some()
            && let Some(seat) = &s.seat
        {
            s.pointer = Some(seat.get_pointer(&self.queue.handle(), ()));
            self.sync()?;
        }
        Ok(())
    }
    pub fn cursor(&self) -> Option<[i32; 2]> {
        self.state.outputs.iter().find_map(|o| {
            let monitor = o.monitor();
            let at = monitor.cursor(o.cursor?);
            monitor.contains(at).then_some(at)
        })
    }
}
impl Dispatch<KdeOutputOrderV1, ()> for State {
    fn event(
        s: &mut Self,
        _: &KdeOutputOrderV1,
        event: order::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            order::Event::Output { output_name } if s.pending_primary.is_none() => {
                s.pending_primary = Some(output_name)
            }
            order::Event::Done => s.primary = s.pending_primary.take(),
            _ => {}
        }
    }
}

impl Dispatch<WlRegistry, ()> for State {
    fn event(
        s: &mut Self,
        r: &WlRegistry,
        e: registry::Event,
        _: &(),
        _: &Connection,
        q: &QueueHandle<Self>,
    ) {
        match e {
            registry::Event::Global {
                name,
                interface,
                version,
            } => {
                macro_rules! bind {
                    ($field:ident,$ty:ty) => {
                        if interface == <$ty>::interface().name && s.$field.is_none() {
                            s.$field = Some(r.bind::<$ty, _, _>(
                                name,
                                version.min(<$ty>::interface().version),
                                q,
                                (),
                            ));
                            return;
                        }
                    };
                }
                bind!(order, KdeOutputOrderV1);
                bind!(logical, Logical);
                bind!(shm, WlShm);
                bind!(sources, Sources);
                bind!(capture, Capture);
                bind!(copy, Copy);
                bind!(pointers, Pointers);
                bind!(keys, Keys);
                bind!(seat, WlSeat);
                if interface == WlOutput::interface().name {
                    s.outputs.push(Output {
                        info: Monitor {
                            global: name,
                            name: format!("output-{name}"),
                            rect: [0; 4],
                            mode: [0; 2],
                            scale: 1,
                            transform: 0,
                        },
                        proxy: r.bind(name, version.min(4), q, name),
                        logical: None,
                        position: false,
                        size: false,
                        watch: None,
                        cursor: None,
                    });
                }
            }
            registry::Event::GlobalRemove { name } => {
                if let Some(i) = s.outputs.iter().position(|o| o.info.global == name) {
                    let o = s.outputs.remove(i);
                    if let Some(w) = o.watch {
                        w.destroy()
                    }
                    if let Some(l) = o.logical {
                        l.destroy()
                    }
                    if o.proxy.version() >= 3 {
                        o.proxy.release()
                    }
                }
            }
            _ => {}
        }
    }
}
impl Dispatch<WlOutput, u32> for State {
    fn event(
        s: &mut Self,
        _: &WlOutput,
        e: output::Event,
        id: &u32,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(o) = s.outputs.iter_mut().find(|o| o.info.global == *id) else {
            return;
        };
        match e {
            output::Event::Geometry {
                x, y, transform, ..
            } => {
                if !o.position {
                    o.info.rect[..2].copy_from_slice(&[x, y]);
                }
                o.info.transform = transform.into();
            }
            output::Event::Mode {
                flags: WEnum::Value(flags),
                width,
                height,
                ..
            } if flags.contains(output::Mode::Current) => o.info.mode = [width, height],
            output::Event::Name { name } => o.info.name = name,
            output::Event::Scale { factor } => o.info.scale = factor.max(1),
            _ => {}
        }
    }
}
impl Dispatch<ZxdgOutputV1, u32> for State {
    fn event(
        s: &mut Self,
        _: &ZxdgOutputV1,
        e: xdg::Event,
        id: &u32,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(o) = s.outputs.iter_mut().find(|o| o.info.global == *id) else {
            return;
        };
        match e {
            xdg::Event::LogicalPosition { x, y } => {
                o.position = true;
                o.info.rect[..2].copy_from_slice(&[x, y]);
            }
            xdg::Event::LogicalSize { width, height } => {
                o.size = true;
                o.info.rect[2..].copy_from_slice(&[width, height]);
            }
            xdg::Event::Name { name } => o.info.name = name,
            _ => {}
        }
    }
}
impl Dispatch<WlSeat, ()> for State {
    fn event(
        s: &mut Self,
        _: &WlSeat,
        e: wl_seat::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(c),
        } = e
        {
            s.can_point = c.contains(wl_seat::Capability::Pointer)
        }
    }
}
impl Dispatch<Watch, u32> for State {
    fn event(
        s: &mut Self,
        _: &Watch,
        e: cursor::Event,
        id: &u32,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let Some(o) = s.outputs.iter_mut().find(|o| o.info.global == *id) {
            match e {
                cursor::Event::Position { x, y } => o.cursor = Some([x, y]),
                cursor::Event::Leave => o.cursor = None,
                _ => {}
            }
        }
    }
}
delegate_noop!(State: ignore Logical);
delegate_noop!(State: ignore WlPointer);
delegate_noop!(State: ignore WlShm);
delegate_noop!(State: ignore Sources);
delegate_noop!(State: ignore Source);
delegate_noop!(State: ignore Capture);
delegate_noop!(State: ignore Copy);
delegate_noop!(State: ignore Pointers);
delegate_noop!(State: ignore Keys);

use rustix::event::{PollFd, PollFlags, poll};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use wl::protocol::wl_callback::WlCallback;

impl Dispatch<WlCallback, Arc<AtomicBool>> for State {
    fn event(
        _: &mut Self,
        _: &WlCallback,
        _: wl::protocol::wl_callback::Event,
        done: &Arc<AtomicBool>,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        done.store(true, Ordering::Release);
    }
}
impl Display {
    fn barrier(&mut self) -> Result<()> {
        let done = Arc::new(AtomicBool::new(false));
        self.conn.display().sync(&self.queue.handle(), done.clone());
        dispatch_until(&mut self.queue, &mut self.state, |_| {
            done.load(Ordering::Acquire)
        })
    }
}

pub fn dispatch_until<T: 'static>(
    queue: &mut EventQueue<T>,
    state: &mut T,
    done: impl Fn(&T) -> bool,
) -> Result<()> {
    dispatch_until_deadline(
        queue,
        state,
        done,
        Instant::now() + Duration::from_millis(500),
        || false,
    )
}

pub fn dispatch_until_deadline<T: 'static>(
    queue: &mut EventQueue<T>,
    state: &mut T,
    done: impl Fn(&T) -> bool,
    end: Instant,
    cancelled: impl Fn() -> bool,
) -> Result<()> {
    loop {
        ensure!(!cancelled(), "Wayland request cancelled");
        queue.dispatch_pending(state)?;
        if done(state) {
            return Ok(());
        }
        queue.flush()?;
        let remaining = end.saturating_duration_since(Instant::now());
        ensure!(!remaining.is_zero(), "Wayland response timed out");
        if let Some(reader) = queue.prepare_read() {
            let fd = reader.connection_fd();
            let mut fds = [PollFd::new(&fd, PollFlags::IN)];
            let wait = remaining.min(Duration::from_millis(20));
            if poll(&mut fds, Some(&wait.try_into()?))? > 0 {
                reader.read()?;
            }
        }
    }
}

#[test]
fn consent_wait_stops_even_when_the_compositor_is_silent() {
    let (local, _remote) = std::os::unix::net::UnixStream::pair().unwrap();
    let conn = Connection::from_socket(local).unwrap();
    let start = Instant::now();
    let err = dispatch_until_deadline(
        &mut conn.new_event_queue(),
        &mut State::default(),
        |_| false,
        start + Duration::from_secs(2),
        || start.elapsed() >= Duration::from_millis(30),
    )
    .unwrap_err();
    assert!(err.to_string().contains("cancelled"));
    assert!(start.elapsed() < Duration::from_secs(1));
}

#[test]
fn silent_peer_never_acknowledges_input() {
    let (local, _remote) = std::os::unix::net::UnixStream::pair().unwrap();
    let conn = Connection::from_socket(local).unwrap();
    let mut d = Display {
        queue: conn.new_event_queue(),
        conn,
        state: State::default(),
    };
    let start = Instant::now();
    assert!(d.barrier().unwrap_err().to_string().contains("timed out"));
    assert!(start.elapsed() < Duration::from_secs(2));
}

pub use keyboard::zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1 as Keyboard;
pub use pointer::zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1 as Pointer;
delegate_noop!(State: ignore Keyboard);
delegate_noop!(State: ignore Pointer);
impl Display {
    pub fn handle(&self) -> QueueHandle<State> {
        self.queue.handle()
    }
}

#[test]
fn cursor_is_in_transformed_buffer_pixels() {
    for t in 0..8 {
        for scale in [1.0_f32, 1.25, 1.5, 2.] {
            let (w, h) = if t % 2 == 1 { (960, 1600) } else { (1600, 960) };
            let m = Monitor {
                global: 1,
                name: String::new(),
                rect: [-120, -h, w, h],
                mode: [1600, 960].map(|v| (v as f32 * scale) as i32),
                scale: scale.ceil() as i32,
                transform: t,
            };
            for x in [0, 16, w / 2, w - 4] {
                for y in [0, 16, h / 2, h - 4] {
                    let pos = m.cursor([x, y].map(|v| (v as f32 * scale) as i32));
                    assert_eq!(pos, [x - 120, y - h]);
                    assert!(m.contains(pos));
                }
            }
        }
    }
}
