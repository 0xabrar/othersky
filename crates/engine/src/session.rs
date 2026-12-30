use crate::{
    ports::*,
    video::Video,
    work::{Context, Work},
};
use othersky_core::*;
use othersky_wire::{Incoming, Offer, Reader, answer_sdp, typed};
use std::{collections::VecDeque, time::Duration};
use tokio::time::Instant;

pub(crate) struct Session {
    pub inbox: Inbox,
    pub start: Instant,
    pub reconnecting: bool,
    pub work: Work,
    reader: Reader,
    layout: Option<Layout>,
    abilities: Option<Abilities>,
    /// Our half of the connection, kept until the offer can say what works here.
    sdp: Option<String>,
    video: Video,
    ready: bool,
    reported_limit: bool,
    opened: Option<Instant>,
    activity: Instant,
    talking: bool,
    talked: Option<Instant>,
    pending: VecDeque<String>,
}
impl Session {
    pub fn new(inbox: Inbox) -> Self {
        let now = Instant::now();
        Self {
            inbox,
            start: now,
            reconnecting: false,
            work: Work::default(),
            reader: Reader::default(),
            layout: None,
            abilities: None,
            sdp: None,
            video: Video::default(),
            ready: false,
            reported_limit: false,
            opened: None,
            activity: now,
            talking: false,
            talked: None,
            pending: VecDeque::new(),
        }
    }
    fn waiting(&self) -> bool {
        self.layout.is_none() || self.abilities.is_none()
    }
    /// Once the picture, the hands and our half of the connection are all there.
    fn offer(&mut self, ctx: &mut Context) {
        let (Some(layout), Some(abilities)) = (&self.layout, self.abilities) else {
            return;
        };
        let Some(sdp) = self.sdp.take() else { return };
        let offer = Offer {
            layout,
            abilities,
            own_pointer: othersky_desktops::Quirks::current().own_pointer,
            options: ctx.options,
            planner: ctx.options.planner,
        };
        ctx.account.offer(
            offer.body_with_sky(&sdp, ctx.parts.hands.sky(layout)),
            self.inbox.clone(),
        );
    }
    pub fn idle(&self) -> bool {
        self.ready && self.pending.is_empty() && self.work.idle()
    }
    /// A new connection remembers nothing. So it waits until nothing is under way between the two
    /// of them either: something just said, or a yes whose step has yet to come.
    pub fn settled(&self) -> bool {
        let past = |at: Option<Instant>, seconds| {
            at.is_none_or(|t| t.elapsed() >= Duration::from_secs(seconds))
        };
        let quiet = !self.talking && !self.work.holds_still();
        self.idle() && quiet && past(self.talked, 5) && past(self.work.answered, 10)
    }
    fn send(&self, text: &str, ctx: &mut Context) -> Result<(), Trouble> {
        if !ctx.parts.link.send(typed(text).1) {
            return Err(Trouble::Lost);
        }
        Ok(())
    }
    pub fn say(&mut self, text: String, ctx: &mut Context) -> Result<(), Trouble> {
        if text.trim().is_empty() {
            return Ok(());
        }
        self.activity = Instant::now();
        if !self.ready {
            self.pending.push_back(text);
            return Ok(());
        }
        if let Some(id) = self.work.question() {
            let yes = text.trim().eq_ignore_ascii_case("yes");
            self.work.answer(&id, yes, crate::AnswerBy::Typed, ctx)?;
            if yes {
                return Ok(());
            }
        }
        self.work.requested(ctx.inbox.sequence());
        ctx.parts.ink.begin_request();
        if ctx.options.planner {
            self.work.revoke(ctx)?;
            self.work.plan.goal(text, ctx)
        } else {
            self.send(&text, ctx)
        }
    }
    pub fn halt(&mut self, ctx: &mut Context) -> Result<(), Trouble> {
        self.pending.clear();
        self.work.halted = true;
        if self.ready {
            self.work.halt(ctx)?;
            ctx.send(othersky_wire::audio_clear())?
        }
        Ok(())
    }
    pub fn poll(&mut self, ctx: &mut Context) -> Result<bool, Trouble> {
        if !self.ready {
            // The desktop may be asking the person whether to share the screen.
            let limit = if self.waiting() { 120 } else { 35 };
            if self.start.elapsed() >= Duration::from_secs(limit)
                || self
                    .opened
                    .is_some_and(|t| t.elapsed() >= Duration::from_secs(8))
            {
                return Err(Trouble::Lost);
            }
            return Ok(false);
        }
        if !self.idle() {
            self.activity = Instant::now()
        } else if let Some(m) = ctx.options.quiet_minutes
            && self.activity.elapsed() >= Duration::from_secs(60 * u64::from(m))
        {
            return Err(Trouble::Quiet(m));
        }
        // A temporary video outage must not answer an open question. Keep
        // the pending send (and its deadline) until it finishes or the question ends.
        if self
            .video
            .can_capture()
            .or_else(|e| self.check_video(e).map(|()| false))?
        {
            ctx.parts.senses.capture()
        }
        Ok(false)
    }
    fn check_video(&self, error: Trouble) -> Result<(), Trouble> {
        if self.work.question().is_some() {
            Ok(())
        } else {
            Err(error)
        }
    }
    pub fn pump(&mut self, ctx: &mut Context) -> Result<bool, Trouble> {
        if !self.ready {
            return Ok(false);
        }
        let layout = self.layout.as_ref().ok_or(Trouble::Screen)?;
        let end = self
            .work
            .pump(layout, self.video.fresh(Instant::now()), ctx)?;
        self.work.phase(ctx);
        Ok(end)
    }
    pub fn microphone(&mut self, muted: bool, ctx: &mut Context) {
        if muted {
            // Nobody will say anymore that they stopped talking.
            self.talking = false
        }
        let sink = (self.ready && !muted).then(|| ctx.parts.link.microphone());
        ctx.parts.senses.transmit(sink);
    }
    fn incoming(
        &mut self,
        msg: &str,
        muted: bool,
        seq: u64,
        at: Instant,
        ctx: &mut Context,
    ) -> Result<bool, Trouble> {
        let event = self.reader.read(msg).map_err(|_| Trouble::Lost)?;
        match event {
            Incoming::Ignored => return Ok(false),
            Incoming::Error {
                code,
                message,
                fatal,
            } => {
                let trouble = match code.as_str() {
                    "rate_limit_exceeded" => Trouble::AllowanceUsedUp,
                    "invalid_session" => Trouble::SignInExpired,
                    _ if !fatal => return Ok(false),
                    _ => Trouble::Refused((!message.is_empty()).then_some(message)),
                };
                if fatal {
                    return Err(trouble);
                }
                // After readiness these are diagnostics. Keep listening until the session closes.
                self.reported_limit = trouble == Trouble::AllowanceUsedUp;
                (ctx.emit)(Event::Trouble(trouble));
                return Ok(false);
            }
            Incoming::Closed { failed } => {
                return if failed.is_some() && !self.reported_limit {
                    Err(Trouble::Lost)
                } else {
                    Ok(true)
                };
            }
            Incoming::Ready { .. } => {
                if self.layout.is_none() {
                    return Err(Trouble::Screen);
                }
                self.ready = true;
                log::line(|| "session: ready".into());
                self.microphone(muted, ctx);
                while let Some(s) = self.pending.pop_front() {
                    self.say(s, ctx)?
                }
            }
            _ if !self.ready => return Err(Trouble::Lost),
            Incoming::Commands(updates) => {
                let epoch = self
                    .layout
                    .as_ref()
                    .filter(|_| self.video.fresh(at))
                    .map(|l| l.epoch);
                self.work.enqueue(updates, epoch, seq, ctx)?;
            }
            Incoming::CancelAsk(id) => self.work.cancel(id.as_deref(), (seq, 0), ctx)?,
            Incoming::Clear => {
                ctx.parts.senses.read("");
                if let Some(draw) = ctx.parts.ink.draw(Draw::Clear) {
                    (ctx.emit)(Event::Draw(draw))
                }
            }
            Incoming::Label(label) => self.work.label(label, ctx),
            Incoming::SafetyStarted => self.work.safety(true),
            Incoming::SafetyFinished { blocked } => {
                self.work.safety(false);
                if let Some(reason) = blocked {
                    // The service has already stopped. Only a local Halt sends audio_clear.
                    self.pending.clear();
                    self.work.halt(ctx)?;
                    (ctx.emit)(Event::Trouble(Trouble::Blocked(reason)))
                }
            }
            Incoming::Accepted { event_id } => self.work.plan.accepted(&event_id),
        }
        self.reported_limit = false;
        self.activity = at;
        Ok(false)
    }
    pub fn receive(
        &mut self,
        seq: u64,
        at: Instant,
        signal: Signal,
        muted: bool,
        ctx: &mut Context,
    ) -> Result<bool, Trouble> {
        match signal {
            Signal::SignedIn => {
                ctx.parts.hands.start(self.inbox.clone());
                ctx.parts.senses.start(ctx.options, self.inbox.clone());
            }
            Signal::Layout(layout) => {
                if self.layout.is_none() {
                    ctx.parts
                        .link
                        .open(ctx.options.computer_sound, self.inbox.clone())
                } else {
                    self.work.moved(ctx)?
                }
                self.video.moved();
                self.reader.resize(layout.size);
                ctx.parts
                    .ink
                    .layout(layout.clone(), std::mem::take(&mut self.reconnecting));
                (ctx.emit)(Event::Layout(layout.clone()));
                if self.layout.replace(layout).is_none() {
                    self.start = Instant::now();
                }
            }
            Signal::Asks => (ctx.emit)(Event::DesktopAsks),
            Signal::Abilities(abilities) => {
                (ctx.emit)(Event::Abilities(abilities));
                self.abilities = Some(abilities);
                self.start = Instant::now();
                self.offer(ctx)
            }
            Signal::Offer(sdp) => {
                self.sdp = Some(sdp);
                self.offer(ctx)
            }
            Signal::Answer(body) => ctx
                .parts
                .link
                .answer(answer_sdp(&body).map_err(|_| Trouble::Lost)?),
            Signal::Open => self.opened = Some(at),
            Signal::Text(text) => return self.incoming(&text, muted, seq, at, ctx),
            Signal::Closed if self.reported_limit => return Ok(true),
            Signal::Closed => return Err(Trouble::Lost),
            Signal::Trouble(t) => return Err(t),
            Signal::Unchanged if self.ready => self.video.send(&mut *ctx.parts.link),
            Signal::Picture(p)
                if self
                    .layout
                    .as_ref()
                    .is_some_and(|l| p.epoch == l.epoch && p.size == l.size) =>
            {
                self.video.update(p);
                if self.ready {
                    self.video.send(&mut *ctx.parts.link)
                }
            }
            Signal::CaptureFailed => self
                .video
                .failure(at, Trouble::Screen)
                .or_else(|e| self.check_video(e))?,
            Signal::Delivered { serial, success } => {
                if success
                    && self.ready
                    && at.elapsed() <= Duration::from_secs(2)
                    && let Some(image) = self.video.delivered(serial)
                {
                    self.work.plan.see(image, ctx)
                }
                self.video
                    .complete(serial, success, at)
                    .or_else(|e| self.check_video(e))?
            }
            #[cfg(test)]
            Signal::PersonInput => self.work.person_input(seq, ctx)?,
            Signal::Refused { id, reason } => self.work.refused(id, reason, ctx)?,
            Signal::Reviewed(result) => {
                let epoch = self.layout.as_ref().ok_or(Trouble::Screen)?.epoch;
                let orders = self.work.plan.reviewed(*result, epoch, ctx);
                if orders.iter().any(|o| {
                    matches!(
                        o,
                        othersky_planner::Order::Directive(_) | othersky_planner::Order::Hold
                    )
                }) {
                    self.work.revoke(ctx)?
                }
                self.work.plan.dispatch(orders, ctx)?;
            }
            #[cfg(test)]
            Signal::Motion => self.work.motion(at),
            Signal::Cursor(event) => (ctx.emit)(event),
            Signal::Landed { id, held, success } => self.work.landed(id, held, success, ctx)?,
            Signal::SpeechStarted if self.ready && !muted && self.work.accepts_speech(seq) => {
                self.activity = at;
                self.work.requested(seq);
                ctx.parts.ink.begin_request()
            }
            Signal::Talking(yes) if self.ready && !muted => {
                (self.talking, self.talked) = (yes, Some(at));
                (ctx.emit)(Event::Talking(yes))
            }
            Signal::Microphone(level) if self.ready && !muted => {
                (ctx.emit)(Event::Hearing(level));
            }
            Signal::ComputerSound(samples) if self.ready && ctx.options.computer_sound => {
                ctx.parts.link.computer_sound(samples)
            }
            Signal::Sound(samples, level) if self.ready => {
                (ctx.emit)(Event::Speaking(level));
                ctx.parts.senses.play(samples)
            }
            _ => {}
        }
        Ok(false)
    }
}
