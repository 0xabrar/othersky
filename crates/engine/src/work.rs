use crate::ports::{Inbox, Parts};
use othersky_core::*;
use othersky_wire::{Update, results, typed};
use std::{
    collections::{HashMap, VecDeque},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::time::Instant;

// The service can withdraw a question and give the next action in one message.
type Position = (u64, usize);

#[derive(Clone)]
struct Stamp {
    plan: Option<othersky_planner::Stamp>,
    epoch: Option<u64>,
    sequence: u64,
    index: usize,
    cancel: Option<Position>,
}
struct Item {
    id: String,
    request: Option<Request>,
    stamp: Stamp,
    cancelled: Option<Position>,
}
enum Running {
    Asking {
        id: String,
        until: Instant,
    },
    Acting {
        id: String,
        go: Arc<AtomicBool>,
        pointer: bool,
    },
    Waiting {
        id: String,
        until: Instant,
    },
}
impl Running {
    fn id(&self) -> &str {
        match self {
            Self::Asking { id, .. } | Self::Acting { id, .. } | Self::Waiting { id, .. } => id,
        }
    }
}
#[derive(Default)]
struct QuestionLog(VecDeque<(Instant, &'static str, usize)>);
impl QuestionLog {
    fn end(&mut self, reason: &'static str) {
        self.0
            .push_back((Instant::now() + Duration::from_secs(3), reason, 0));
    }
    fn action(&mut self) {
        let now = Instant::now();
        for (until, _, count) in &mut self.0 {
            if now < *until {
                *count += 1;
            }
        }
    }
    fn finished(&mut self, closing: bool) -> Option<(&'static str, usize)> {
        if !closing && self.0.front()?.0 > Instant::now() {
            return None;
        }
        self.0.pop_front().map(|(_, reason, count)| (reason, count))
    }
    fn print(&mut self, closing: bool) {
        while let Some((reason, count)) = self.finished(closing) {
            log::line(|| format!("{reason} {count}"));
        }
    }
}
#[derive(Default)]
pub(crate) struct Work {
    log: QuestionLog,
    queue: VecDeque<Item>,
    stream: HashMap<String, Stamp>,
    running: Option<Running>,
    cutoff: u64,
    withdrawn: Position,
    pub halted: bool,
    /// Actions up to here are dropped, because the person used the computer meanwhile. Answers stay.
    interrupted: u64,
    targeted: std::collections::HashSet<String>,
    held: Vec<String>,
    motion: Option<Instant>,
    /// Until when it holds still for the person who types to it.
    typing: Option<Instant>,
    yielding: bool,
    checking: bool,
    phase: Phase,
    pub plan: crate::planning::Planning,
    last_command: Option<Instant>,
    /// When a question was last answered or taken back.
    pub answered: Option<Instant>,
    shown_busy: bool,
    titled: bool,
    last_input: Option<Instant>,
    warned: bool,
    acting: Option<Request>,
    /// When the person last said yes.
    allowed: Option<Instant>,
}
pub(crate) struct Context<'a> {
    pub parts: &'a mut Parts,
    pub account: &'a mut dyn crate::ports::Accounts,
    pub emit: &'a (dyn Fn(Event) + Send + Sync),
    pub inbox: &'a Inbox,
    pub options: &'a Options,
    pub start: Instant,
}
impl Context<'_> {
    pub(crate) fn send(&mut self, message: String) -> Result<(), Trouble> {
        self.parts
            .link
            .send(message)
            .then_some(())
            .ok_or(Trouble::Lost)
    }
}
fn pointer(a: &Action) -> bool {
    matches!(
        a,
        Action::Click { .. }
            | Action::Move(_)
            | Action::Drag { .. }
            | Action::Scroll { .. }
            | Action::Hold(Held::Button(..))
    )
}
fn exempt(r: &Request) -> bool {
    matches!(r, Request::CancelAsk(_) | Request::Act(Action::Release(_)))
}
/// Something done to the person's computer. Skydive also sends short waits all the time while it
/// only listens, and draws answers. Neither is work, and neither gets in the person's way.
fn deed(r: &Request) -> bool {
    matches!(r, Request::Act(a) if !matches!(a, Action::Release(_) | Action::Wait(_)))
}
impl Work {
    fn ended(&mut self, reason: &'static str) {
        if log::on() {
            self.log.end(reason);
        }
    }
    fn timeout(&mut self, ctx: &mut Context) -> Result<(), Trouble> {
        self.ended("time");
        self.halted = true;
        (ctx.emit)(Event::Trouble(Trouble::Unanswered));
        self.deny(ctx.inbox.sequence(), ctx)
    }
    pub fn idle(&self) -> bool {
        self.running.is_none()
            && self.queue.is_empty()
            && !self.checking
            && !self.plan.busy()
            && !self.working()
    }
    fn working(&self) -> bool {
        self.titled
            || matches!(self.running, Some(Running::Acting { .. }))
            || self
                .queue
                .iter()
                .any(|i| i.request.as_ref().is_some_and(deed))
            || self
                .last_command
                .is_some_and(|t| t.elapsed() < Duration::from_secs(10))
    }
    pub fn label(&mut self, s: String, ctx: &mut Context) {
        if self.halted {
            return;
        }
        self.titled = !s.is_empty();
        if !self.titled {
            self.last_command = None;
            self.release(ctx);
        }
        self.plan.report(&s, false);
        (ctx.emit)(Event::Task(s));
    }
    fn finish(&mut self, ctx: &Context) {
        self.last_command = None;
        if std::mem::take(&mut self.titled) {
            (ctx.emit)(Event::Task(String::new()))
        }
    }
    pub fn question(&self) -> Option<String> {
        if let Some(Running::Asking { id, .. }) = &self.running {
            Some(id.clone())
        } else {
            None
        }
    }
    pub fn accepts_speech(&self, sequence: u64) -> bool {
        !self.halted || sequence > self.cutoff
    }
    pub fn requested(&mut self, sequence: u64) {
        if self.halted {
            self.cutoff = self.cutoff.max(sequence);
            self.halted = false;
        }
        self.warned = false
    }
    pub fn refused(
        &mut self,
        id: String,
        reason: OffLimits,
        ctx: &mut Context,
    ) -> Result<(), Trouble> {
        if matches!(&self.running,Some(Running::Acting{id:key,..}) if key==&id) && !self.warned {
            self.warned = true;
            (ctx.emit)(Event::Trouble(Trouble::OffLimits(reason)));
        }
        self.landed(id, vec![], false, ctx)
    }
    /// Skydive never says when it is done, so this goes by what it does. Live, its steps within one
    /// job came less than four seconds apart, thinking included.
    fn busy(&self) -> bool {
        self.titled
            || !self.held.is_empty()
            || self
                .last_command
                .is_some_and(|t| t.elapsed() < Duration::from_secs(4))
            || matches!(self.running, Some(Running::Acting { .. }))
            || self
                .queue
                .iter()
                .any(|i| i.request.as_ref().is_some_and(deed))
    }
    pub fn phase(&mut self, ctx: &Context) {
        let busy = self.busy();
        if self.shown_busy != busy {
            self.shown_busy = busy;
            (ctx.emit)(Event::Busy(busy))
        }
        // Re-announce work after the app leaves its question and returns to Listening.
        if self.question().is_some() {
            self.phase = Phase::Listening;
            return;
        }
        let next = if self.checking {
            Phase::Checking
        } else if self.working() {
            Phase::Working
        } else {
            Phase::Listening
        };
        if self.phase != next {
            self.phase = next;
            (ctx.emit)(Event::Phase(next))
        }
    }
    pub fn safety(&mut self, checking: bool) {
        self.plan.safety(checking);
        self.checking = checking
    }
    #[cfg(test)]
    pub fn motion(&mut self, at: Instant) {
        self.motion = Some(at)
    }
    /// The person types to it, and a move of the mouse could take the keyboard from them.
    pub fn holds_still(&self) -> bool {
        self.typing.is_some_and(|until| Instant::now() < until)
    }
    /// What waited meanwhile is dropped at the end, so Skydive looks at the screen again.
    pub fn typing(&mut self, yes: bool, ctx: &mut Context) -> Result<(), Trouble> {
        /// Skydive's own click can open the field too, and then nobody closes it.
        const LONGEST: Duration = Duration::from_secs(60);
        self.typing = yes.then(|| Instant::now() + LONGEST);
        if !yes && self.yielding {
            self.person_input(ctx.inbox.sequence(), ctx)?
        }
        Ok(())
    }
    pub fn person_input(&mut self, sequence: u64, ctx: &mut Context) -> Result<(), Trouble> {
        if self.question().is_none()
            && (self.yielding
                || self
                    .motion
                    .is_some_and(|t| t.elapsed() < Duration::from_millis(1500)))
        {
            self.interrupted = self.interrupted.max(sequence);
            if matches!(self.running, Some(Running::Acting { .. })) {
                self.revoke(ctx)?;
            }
        }
        Ok(())
    }
    pub fn revoke(&mut self, ctx: &mut Context) -> Result<(), Trouble> {
        self.release(ctx);
        self.acting = None;
        if let Some(active) = self.running.take() {
            if let Running::Asking { id, .. } = &active {
                (ctx.emit)(Event::AskOver(id.clone()))
            }
            self.result(active.id().into(), Outcome::Failed, ctx)?;
        }
        Ok(())
    }
    fn yielding(&mut self, yes: bool, ctx: &Context) {
        if self.yielding != yes {
            self.yielding = yes;
            (ctx.emit)(Event::Yielding(yes))
        }
    }
    pub fn enqueue(
        &mut self,
        updates: Vec<Update>,
        epoch: Option<u64>,
        sequence: u64,
        ctx: &mut Context,
    ) -> Result<(), Trouble> {
        let mut stamp = Stamp {
            epoch,
            sequence,
            plan: self.plan.stamp(),
            index: 0,
            cancel: None,
        };
        for (index, u) in updates.into_iter().enumerate() {
            stamp.index = index;
            match u {
                Update::Begun { id } => {
                    self.stream.entry(id).or_insert_with(|| stamp.clone());
                }
                Update::Ready(cmd) => {
                    let (id, request) = match cmd {
                        Ok(c) => (c.id, Some(c.request)),
                        Err(e) => (e.id, None),
                    };
                    if self.halted {
                        self.cutoff = self.cutoff.max(sequence);
                    }
                    if sequence > self.cutoff && request.as_ref().is_some_and(deed) {
                        self.last_command = Some(Instant::now())
                    }
                    let started = self.stream.remove(&id).unwrap_or_else(|| stamp.clone());
                    let admission = Stamp {
                        plan: started.plan,
                        cancel: started.cancel,
                        sequence: started.sequence,
                        index: started.index,
                        epoch: epoch.filter(|e| Some(*e) == started.epoch),
                    };
                    if let Some(Request::CancelAsk(target)) = &request {
                        self.cancel(target.as_deref(), (sequence, index), ctx)?
                    }
                    let cancelled = if matches!(request, Some(Request::Ask(_))) {
                        if self.targeted.remove(&id) {
                            Some((sequence, index))
                        } else {
                            admission.cancel
                        }
                    } else {
                        None
                    };
                    self.queue.push_back(Item {
                        id,
                        request,
                        stamp: admission,
                        cancelled,
                    });
                }
            }
        }
        Ok(())
    }
    pub fn cancel(
        &mut self,
        target: Option<&str>,
        position: Position,
        ctx: &mut Context,
    ) -> Result<(), Trouble> {
        let matches = |id: &str| target.is_none_or(|t| t == id);
        if matches!(&self.running,Some(Running::Asking{id,..}) if matches(id)) {
            if matches!(self.running, Some(Running::Asking { until, .. }) if Instant::now() >= until)
            {
                return self.timeout(ctx);
            }
            self.ended("withdrawn");
            self.answered = Some(Instant::now());
            self.withdrawn = self.withdrawn.max(position);
            self.plan.confirmation(false);
            self.revoke(ctx)?;
        } else {
            // Scan before dispatch so a later cancel in this batch cannot flash a question.
            let mut found = false;
            for item in &mut self.queue {
                if matches!(&item.request, Some(Request::Ask(_))) && matches(&item.id) {
                    found = true;
                    item.cancelled = Some(position);
                }
            }
            for (id, stamp) in &mut self.stream {
                if matches(id) {
                    found = true;
                    stamp.cancel = Some(position)
                }
            }
            if !found && let Some(id) = target {
                self.targeted.insert(id.to_string());
            }
        }
        Ok(())
    }
    fn result(&self, id: String, outcome: Outcome, ctx: &mut Context) -> Result<(), Trouble> {
        if let Some(msg) = results(
            &[(id, outcome)],
            &self.held,
            ctx.start.elapsed().as_micros() as u64,
        ) {
            ctx.send(msg)?
        }
        Ok(())
    }
    fn release(&mut self, ctx: &mut Context) {
        if let Some(Running::Acting { go, .. }) = &self.running {
            go.store(false, Ordering::Release)
        }
        ctx.parts.hands.let_go();
        self.held.clear();
        self.yielding(false, ctx);
    }
    pub fn stop(&mut self, ctx: &mut Context) {
        self.release(ctx);
        if let Some(Running::Asking { id, .. }) = &self.running {
            (ctx.emit)(Event::AskOver(id.clone()))
        }
        self.log.print(true);
        // Best effort only. Nothing waits for an acknowledgement during shutdown.
        let failed: Vec<_> = self
            .running
            .iter()
            .map(|r| r.id().to_string())
            .map(|id| (id, Outcome::Failed))
            .chain(self.queue.drain(..).map(|item| (item.id, Outcome::Failed)))
            .collect();
        if let Some(msg) = results(&failed, &[], ctx.start.elapsed().as_micros() as u64) {
            ctx.parts.link.send(msg);
        }
        self.plan.stop(ctx);
        self.acting = None;
        self.finish(ctx);
        ctx.parts.senses.quiet();
    }
    fn deny(&mut self, sequence: u64, ctx: &mut Context) -> Result<(), Trouble> {
        self.cutoff = self.cutoff.max(sequence);
        self.plan.stop(ctx);
        self.finish(ctx);
        self.revoke(ctx)
    }
    pub fn halt(&mut self, ctx: &mut Context) -> Result<(), Trouble> {
        self.checking = false;
        ctx.parts.senses.quiet();
        self.deny(ctx.inbox.sequence(), ctx)
    }
    pub fn answer(
        &mut self,
        key: &str,
        yes: bool,
        by: crate::AnswerBy,
        ctx: &mut Context,
    ) -> Result<(), Trouble> {
        if let Some(Running::Asking { id, until }) = &self.running
            && id == key
        {
            if Instant::now() >= *until {
                return self.timeout(ctx);
            }
            self.ended(match by {
                crate::AnswerBy::TabOrClick => "Tab or click",
                crate::AnswerBy::Typed => "typed",
                crate::AnswerBy::Escape => "Escape",
                crate::AnswerBy::Time => "time",
            });
            if !yes {
                self.halted = true;
                return self.deny(ctx.inbox.sequence(), ctx);
            }
            self.allowed = Some(Instant::now());
            self.answered = self.allowed;
            self.plan.confirmation(false);
            (ctx.emit)(Event::AskOver(key.into()));
            self.running = None;
            // The service refuses every form of success for a question. So it ends as not done, and
            // the yes follows in words that the session's context explains.
            self.result(key.into(), Outcome::Failed, ctx)?;
            ctx.send(typed("Approved with Tab.").1)?;
        }
        Ok(())
    }
    pub fn landed(
        &mut self,
        id: String,
        held: Vec<String>,
        success: bool,
        ctx: &mut Context,
    ) -> Result<(), Trouble> {
        if !matches!(&self.running,Some(Running::Acting{id:key,..}) if key==&id) {
            return Ok(());
        }
        self.running = None;
        if let Some(r) = self.acting.take() {
            self.plan.record(&r, success)
        }
        self.held = held;
        self.result(
            id,
            if success {
                Outcome::Done
            } else {
                Outcome::Failed
            },
            ctx,
        )
    }
    pub fn moved(&mut self, ctx: &mut Context) -> Result<(), Trouble> {
        if matches!(self.running, Some(Running::Acting { pointer: true, .. })) {
            self.deny(ctx.inbox.sequence(), ctx)?
        }
        Ok(())
    }
    pub fn pump(
        &mut self,
        layout: &Layout,
        fresh: bool,
        ctx: &mut Context,
    ) -> Result<bool, Trouble> {
        let now = Instant::now();
        self.log.print(false);
        let (motion, input) = ctx.parts.hands.person();
        self.motion = self.motion.max(motion);
        if self
            .motion
            .is_some_and(|t| t.elapsed() < Duration::from_millis(1500))
            && matches!(self.running, Some(Running::Acting { .. }))
        {
            self.revoke(ctx)?;
        }
        if input > self.last_input {
            self.last_input = input;
            // The click or key that said yes is not the person taking over.
            let said_yes = input <= self.allowed;
            if !said_yes && (self.yielding || input >= self.motion) {
                self.person_input(ctx.inbox.sequence(), ctx)?;
            }
        }
        match &self.running {
            Some(Running::Asking { until, .. }) if now >= *until => self.timeout(ctx)?,
            Some(Running::Waiting { id, until }) if now >= *until => {
                let id = id.clone();
                self.running = None;
                self.result(id, Outcome::Done, ctx)?
            }
            Some(_) => return Ok(false),
            None => {}
        }
        // Release held keys and buttons when an untitled task expires.
        if self.last_command.is_some() && !self.working() && self.queue.is_empty() {
            self.last_command = None;
            self.release(ctx);
        }
        // Bound each pass so a large batch cannot starve local Stop.
        for _ in 0..32 {
            let Some(item) = self.queue.front() else {
                self.yielding(false, ctx);
                break;
            };
            if let Some(seq) = item.cancelled {
                if let Some(cancelled) = self.queue.pop_front() {
                    self.withdrawn = self.withdrawn.max(seq);
                    self.result(cancelled.id, Outcome::Failed, ctx)?;
                }
                continue;
            }
            let allowed = item.request.as_ref().is_some_and(|r| {
                exempt(r)
                    || (item.stamp.sequence > self.cutoff
                        && (item.stamp.sequence, item.stamp.index) > self.withdrawn
                        && !(deed(r) && item.stamp.sequence <= self.interrupted)
                        && self.plan.allows(&item.stamp.plan, r))
            });
            let points = matches!(&item.request,Some(Request::Act(a)) if pointer(a));
            let valid = allowed && (!points || (fresh && item.stamp.epoch == Some(layout.epoch)));
            if valid
                && item.request.as_ref().is_some_and(deed)
                && (self.holds_still()
                    || self
                        .motion
                        .is_some_and(|t| t.elapsed() < Duration::from_millis(1500)))
            {
                self.yielding(true, ctx);
                break;
            }
            self.yielding(false, ctx);
            let Some(Item { id, request, .. }) = self.queue.pop_front() else {
                break;
            };
            let Some(request) = request.filter(|_| valid) else {
                if points {
                    self.release(ctx)
                }
                self.result(id, Outcome::Failed, ctx)?;
                continue;
            };
            if deed(&request) {
                self.log.action();
            }
            let success = match request {
                Request::Act(Action::Wait(duration)) => {
                    self.running = Some(Running::Waiting {
                        id,
                        until: now + duration,
                    });
                    break;
                }
                Request::Act(action) => {
                    if self.plan.stamp().is_some() {
                        self.acting = Some(Request::Act(action.clone()))
                    }
                    let go = Arc::new(AtomicBool::new(true));
                    ctx.parts.hands.run(
                        id.clone(),
                        action,
                        layout.clone(),
                        ctx.options.pace,
                        go.clone(),
                        ctx.inbox.clone(),
                    );
                    self.running = Some(Running::Acting {
                        id,
                        go,
                        pointer: points,
                    });
                    break;
                }
                Request::Ask(q) => {
                    self.release(ctx);
                    self.finish(ctx);
                    // Our pointer waits on the button it asks about. Whether it gets there
                    // changes nothing, so nobody listens for that.
                    if let Some([x, y]) = q.about {
                        ctx.parts.hands.run(
                            format!("hover {id}"),
                            Action::Move([Axis::At(x), Axis::At(y)]),
                            layout.clone(),
                            ctx.options.pace,
                            Arc::new(AtomicBool::new(true)),
                            ctx.inbox.clone(),
                        );
                    }
                    self.plan.confirmation(true);
                    (ctx.emit)(Event::Ask(q));
                    self.running = Some(Running::Asking {
                        id,
                        until: now + Duration::from_secs(60),
                    });
                    break;
                }
                Request::Draw(d) => {
                    if let Some(draw) = ctx.parts.ink.draw(d) {
                        if let Draw::Text {
                            text, label: false, ..
                        } = &draw
                        {
                            self.release(ctx);
                            self.finish(ctx);
                            ctx.parts.senses.read(text);
                            self.plan.report(text, true)
                        }
                        if matches!(draw, Draw::Clear) {
                            ctx.parts.senses.read("")
                        }
                        (ctx.emit)(Event::Draw(draw));
                        true
                    } else {
                        log::line(|| "understood, but could not be drawn".into());
                        false
                    }
                }
                Request::Nothing | Request::CancelAsk(_) => true,
                Request::Hangup => {
                    self.result(id, Outcome::Done, ctx)?;
                    return Ok(true);
                }
            };
            self.result(
                id,
                if success {
                    Outcome::Done
                } else {
                    Outcome::Failed
                },
                ctx,
            )?;
        }
        Ok(false)
    }
}

#[cfg(test)]
#[tokio::test(start_paused = true)]
async fn question_log_counts_only_actions_in_each_three_second_window() {
    let mut log = QuestionLog::default();
    log.end("withdrawn");
    log.action();
    tokio::time::advance(Duration::from_secs(2)).await;
    log.end("typed");
    log.action();
    tokio::time::advance(Duration::from_secs(1)).await;
    log.action();
    assert_eq!(log.finished(false), Some(("withdrawn", 2)));
    assert_eq!(log.finished(false), None);
    assert_eq!(log.finished(true), Some(("typed", 2)));
    assert_eq!(log.finished(true), None);
}
