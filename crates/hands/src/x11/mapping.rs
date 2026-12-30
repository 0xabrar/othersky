use super::*;
use std::sync::{Mutex, mpsc};

struct Lease {
    code: u8,
    symbol: u32,
    until: Instant,
}

pub(super) struct Mapping {
    leases: Arc<Mutex<Vec<Lease>>>,
    wake: mpsc::Sender<()>,
}

fn keyboard(c: &RustConnection) -> Result<GetKeyboardMappingReply> {
    let setup = c.setup();
    Ok(
        c.get_keyboard_mapping(setup.min_keycode, setup.max_keycode - setup.min_keycode + 1)?
            .reply()?,
    )
}

fn restore(c: &RustConnection, lease: &Lease) -> Result<()> {
    let row = c.get_keyboard_mapping(lease.code, 1)?.reply()?;
    if row.keysyms.first() == Some(&lease.symbol) {
        c.change_keyboard_mapping(1, lease.code, 1, &[0])?.check()?;
    }
    Ok(())
}

impl Mapping {
    pub fn new(c: Arc<RustConnection>) -> Result<Self> {
        let leases = Arc::new(Mutex::new(Vec::<Lease>::new()));
        let pending = leases.clone();
        let (wake, rx) = mpsc::channel();
        // Slow clients ask X for the symbol after delivery. Keep it alive even after drop.
        thread::Builder::new()
            .name("key-restore".into())
            .spawn(move || {
                while rx.recv().is_ok() {
                    loop {
                        let Ok(mut list) = pending.lock() else { return };
                        list.retain(|lease| {
                            if lease.until > Instant::now() {
                                return true;
                            }
                            let _ = restore(&c, lease);
                            false
                        });
                        let Some(next) = list.iter().map(|l| l.until).min() else {
                            break;
                        };
                        drop(list);
                        thread::sleep(next.saturating_duration_since(Instant::now()));
                    }
                }
            })?;
        Ok(Self { leases, wake })
    }
    pub fn lookup(&self, c: &RustConnection, symbol: u32, go: &AtomicBool) -> Result<u8> {
        loop {
            check(go)?;
            let mut leases = self
                .leases
                .lock()
                .map_err(|_| anyhow::anyhow!("Keyboard unavailable"))?;
            let map = keyboard(c)?;
            let min = c.setup().min_keycode;
            let rows = map
                .keysyms
                .chunks_exact(map.keysyms_per_keycode as usize)
                .enumerate();
            let until = Instant::now() + Duration::from_secs(3);
            let mut empty = None;
            for (i, row) in rows {
                let code = min + i as u8;
                if row[0] == symbol && row.iter().step_by(2).all(|s| *s == 0 || *s == symbol) {
                    if let Some(lease) = leases.iter_mut().find(|l| l.code == code) {
                        lease.until = until;
                    }
                    return Ok(code);
                }
                if row.iter().all(|s| *s == 0) {
                    empty = Some(code)
                }
            }
            if let Some(code) = empty {
                c.change_keyboard_mapping(1, code, 2, &[symbol, symbol])?
                    .check()?;
                if leases.is_empty() {
                    self.wake.send(())?
                }
                leases.push(Lease {
                    code,
                    symbol,
                    until,
                });
                return Ok(code);
            }
            ensure!(!leases.is_empty(), "No free keyboard mapping");
            drop(leases);
            wait(Duration::from_millis(5), go)?;
        }
    }
}
