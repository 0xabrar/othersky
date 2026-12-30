use crate::ports::Link;
use othersky_core::{Picture, Trouble};
use std::time::Duration;
use tokio::time::Instant;

#[derive(Default)]
pub(crate) struct Video {
    serial: u64,
    pending: Option<(u64, Instant)>,
    delivered: Option<Instant>,
    sent_once: bool,
    failures: u32,
    outage: Option<Instant>,
    image: Option<Picture>,
    in_flight: Option<Picture>,
}
impl Video {
    pub fn can_capture(&self) -> Result<bool, Trouble> {
        match self.pending {
            Some((_, since)) if since.elapsed() >= Duration::from_secs(4) => Err(Trouble::Screen),
            Some(_) => Ok(false),
            None => Ok(true),
        }
    }
    pub fn moved(&mut self) {
        self.pending = None;
        self.delivered = None;
        self.in_flight = None;
        self.image = None;
    }
    pub fn fresh(&self, at: Instant) -> bool {
        self.delivered
            .is_some_and(|t| at >= t && at - t <= Duration::from_secs(2))
    }
    pub fn update(&mut self, image: Picture) {
        self.image = Some(image);
    }
    pub fn send(&mut self, link: &mut dyn Link) {
        if self.pending.is_none()
            && let Some(p) = self.image.clone()
        {
            self.serial += 1;
            self.pending = Some((self.serial, Instant::now()));
            self.in_flight = Some(p.clone());
            link.picture(self.serial, p);
        }
    }
    pub fn delivered(&self, serial: u64) -> Option<&Picture> {
        self.pending
            .filter(|(id, _)| *id == serial)
            .and(self.in_flight.as_ref())
    }
    pub fn complete(&mut self, serial: u64, success: bool, at: Instant) -> Result<(), Trouble> {
        if !matches!(self.pending,Some((id,_)) if id==serial) {
            return Ok(());
        }
        self.pending = None;
        if !success {
            // Keep the newest capture for a retry even when the desktop is still.
            let image = self.image.take();
            self.failure(at, Trouble::Lost)?;
            self.image = image;
            return Ok(());
        }
        self.sent_once = true;
        self.delivered = Some(at);
        self.failures = 0;
        self.outage = None;
        Ok(())
    }
    pub fn failure(&mut self, at: Instant, reason: Trouble) -> Result<(), Trouble> {
        self.delivered = None;
        self.pending = None;
        self.in_flight = None;
        self.image = None;
        self.failures += 1;
        let since = *self.outage.get_or_insert(at);
        if self.failures >= 3
            && (!self.sent_once || at.duration_since(since) >= Duration::from_secs(10))
        {
            return Err(reason);
        }
        Ok(())
    }
}
