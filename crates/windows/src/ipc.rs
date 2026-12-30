use serde_json::Value;
use socket2::{Domain, SockAddr, Socket, Type};
use std::{
    io::{Read, Write},
    os::unix::net::UnixStream,
    path::PathBuf,
    time::{Duration, Instant},
};

const MAX: usize = 4 * 1024 * 1024;

pub struct Ipc {
    path: PathBuf,
    stream: Option<UnixStream>,
}

pub enum Request<'a> {
    Tree,
    Niri(&'a str),
    Hypr(&'a str),
}

impl Ipc {
    pub fn new(path: PathBuf) -> Self {
        Self { path, stream: None }
    }

    pub fn ask(&mut self, request: Request, end: Instant) -> Option<Value> {
        // Never reuse a timed out stream. Its reply belongs to a different input event.
        let mut stream = match self.stream.take() {
            Some(stream) => stream,
            None => {
                let socket = Socket::new(Domain::UNIX, Type::STREAM, None).ok()?;
                // Even connect can wait if the compositor's accept queue fills.
                socket.set_nonblocking(true).ok()?;
                socket.connect(&SockAddr::unix(&self.path).ok()?).ok()?;
                socket.into()
            }
        };
        let mut header = *b"i3-ipc\0\0\0\0\0\0\0\0";
        header[10..].copy_from_slice(&4u32.to_ne_bytes());
        let command;
        let bytes = match request {
            Request::Tree => &header[..],
            Request::Hypr(cmd) => cmd.as_bytes(),
            Request::Niri(cmd) => {
                command = format!("\"{cmd}\"\n");
                command.as_bytes()
            }
        };
        stream.write_all(bytes).ok()?;
        stream.set_nonblocking(false).ok()?;
        let mut read = |buf: &mut [u8]| {
            stream
                .set_read_timeout(Some(end.checked_duration_since(Instant::now())?))
                .ok()?;
            stream.read(buf).ok()
        };
        let mut remaining = MAX;
        if matches!(request, Request::Tree) {
            let mut reply = [0; 14];
            let mut filled = 0;
            while filled < reply.len() {
                let n = read(&mut reply[filled..])?;
                if n == 0 {
                    return None;
                }
                filled += n;
            }
            if reply[..6] != header[..6] || reply[10..] != header[10..] {
                return None;
            }
            remaining = u32::from_ne_bytes(reply[6..10].try_into().ok()?) as usize;
            if remaining > MAX {
                return None;
            }
        }
        let mut body = Vec::new();
        let mut buffer = [0; 8192];
        loop {
            let n = read(&mut buffer)?;
            if n == 0 {
                if matches!(request, Request::Hypr(_)) {
                    break;
                }
                return None;
            }
            remaining = remaining.checked_sub(n)?;
            body.extend_from_slice(&buffer[..n]);
            match request {
                Request::Tree if remaining == 0 => break,
                Request::Niri(_) if body.ends_with(b"\n") => break,
                _ => (),
            }
        }
        let value = serde_json::from_slice(&body).ok()?;
        if Instant::now() > end {
            return None;
        }
        // Hyprland closes the request socket after one command.
        if !matches!(request, Request::Hypr(_)) {
            stream.set_nonblocking(true).ok()?;
            self.stream = Some(stream);
        }
        Some(value)
    }
}

/// A busy compositor can take several frames to answer.
pub fn deadline() -> Instant {
    Instant::now() + Duration::from_millis(100)
}
