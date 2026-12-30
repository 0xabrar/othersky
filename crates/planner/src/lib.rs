//! Step planning. The engine supplies monotonic time and successfully sent frames.
//! Stamp each batch and first fragment on arrival, then check again before execution.
//! Release local inputs on revocation or replacement, before sending new orders.
mod backend;
mod progress;
pub use backend::{Review, Reviewed, Token, TokenSource};
use othersky_core::{Action, Options, Picture, Plan, Request};
use progress::{Progress, push};
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio_util::sync::CancellationToken;

#[derive(PartialEq, Eq)]
pub enum Order {
    Directive(String),
    Message(String),
    Hold,
    Ask(String),
    Finished(String),
}

impl Order {
    /// Send each Some as a fresh typed event. Ask and Finished are local only.
    pub fn typed(&self) -> Option<String> {
        match self {
            Self::Directive(s) => Some(format!("[Planner] Directive: {s}")),
            Self::Message(s) => Some(format!("[Planner] Message: {s}")),
            Self::Hold => Some(
                "[Planner] Hold. Stop work, release held inputs and wait for a new directive."
                    .into(),
            ),
            _ => None,
        }
    }
}

#[derive(PartialEq, Eq)]
pub enum State {
    Running,
    Paused,
    Asking(String),
    Stopped,
}

/// Opaque so even two successive goals with the same text cannot share authority.
#[derive(Clone)]
pub struct Stamp(Option<Arc<()>>);

struct Dispatch {
    text: String,
    sent: Option<(String, Instant)>,
    accepted: bool,
}
impl Dispatch {
    fn new(text: &str) -> Self {
        Self {
            text: text.into(),
            sent: None,
            accepted: false,
        }
    }
    fn context(&self, now: Instant) -> Value {
        json!({"text":self.text,"accepted":self.accepted,"age_seconds":self.sent.as_ref().map(|(_,t)|now.duration_since(*t).as_secs())})
    }
}

pub struct Planner {
    goal: String,
    instructions: String,
    notes: String,
    updates: VecDeque<String>,
    state: State,
    directive: Option<Dispatch>,
    message: Option<Dispatch>,
    authority: Arc<()>,
    safety: bool,
    confirming: bool,
    memory: String,
    exchange: Vec<Value>,
    progress: Progress,
    started: Option<Instant>,
    last: Option<Instant>,
    pending: Option<CancellationToken>,
}

impl Planner {
    /// Construct only for an opted-in session with a typed goal.
    pub fn plan(goal: String, options: &Options) -> Self {
        Self {
            state: if options.planner && !goal.trim().is_empty() {
                State::Running
            } else {
                State::Stopped
            },
            goal,
            instructions: options.instructions.clone(),
            notes: String::new(),
            updates: VecDeque::new(),
            directive: None,
            message: None,
            authority: Arc::new(()),
            safety: false,
            confirming: false,
            memory: String::new(),
            exchange: vec![],
            progress: Progress::default(),
            started: None,
            last: None,
            pending: None,
        }
    }
    pub fn state(&self) -> &State {
        &self.state
    }
    pub fn status(&self) -> Plan {
        if self.state == State::Stopped {
            return Plan::default();
        }
        Plan {
            goal: self.goal.clone(),
            step: self
                .directive
                .as_ref()
                .map(|d| d.text.clone())
                .unwrap_or_default(),
            question: match &self.state {
                State::Asking(q) => Some(q.clone()),
                _ => None,
            },
        }
    }
    pub fn latest_report(&self) -> Option<&str> {
        self.progress.latest()
    }
    pub fn received(&self) -> bool {
        self.directive.as_ref().is_some_and(|d| d.accepted)
    }
    pub fn stamp(&self) -> Stamp {
        Stamp((self.received() && !self.safety && !self.confirming).then(|| self.authority.clone()))
    }
    pub fn allows(&self, stamp: &Stamp, request: &Request) -> bool {
        match request {
            Request::Hangup
            | Request::CancelAsk(_)
            | Request::Act(Action::Release(_) | Action::Wait(_)) => true,
            Request::Act(_) | Request::Ask(_) => {
                !self.safety
                    && !self.confirming
                    && stamp
                        .0
                        .as_ref()
                        .is_some_and(|a| Arc::ptr_eq(a, &self.authority))
            }
            _ => true,
        }
    }
    /// Register immediately after sending. Never reuse event IDs.
    pub fn sent(&mut self, order: &Order, id: String, now: Instant) {
        let (target, text) = match order {
            Order::Directive(s) => (&mut self.directive, s),
            Order::Message(s) => (&mut self.message, s),
            _ => return,
        };
        if let Some(d) = target
            && d.sent.is_none()
            && d.text == *text
            && !id.trim().is_empty()
        {
            d.sent = Some((id, now));
        }
    }
    pub fn accepted(&mut self, id: &str) {
        for d in [&mut self.directive, &mut self.message]
            .into_iter()
            .flatten()
        {
            if d.sent.as_ref().is_some_and(|(event, _)| event == id) {
                d.accepted = true
            }
        }
    }
    fn cancel(&mut self) {
        if let Some(token) = self.pending.take() {
            token.cancel()
        }
        self.last = None;
    }
    fn revoke(&mut self) -> Vec<Order> {
        self.cancel();
        self.authority = Arc::new(());
        self.message = None;
        if self.directive.take().is_some() {
            vec![Order::Hold]
        } else {
            vec![]
        }
    }
    pub fn stop(&mut self) -> Vec<Order> {
        self.state = State::Stopped;
        self.revoke()
    }
    pub fn pause(&mut self) -> Vec<Order> {
        if self.state == State::Running {
            self.state = State::Paused
        }
        self.revoke()
    }
    pub fn resume(&mut self) {
        if self.state == State::Paused {
            self.state = State::Running
        }
    }
    /// A typed answer also resumes the same goal.
    pub fn correct(&mut self, text: &str) -> Vec<Order> {
        if self.state == State::Stopped || text.trim().is_empty() {
            return vec![];
        }
        push(&mut self.updates, text.trim().to_owned());
        self.state = State::Running;
        self.revoke()
    }
    pub fn notes(&mut self, text: String) -> Vec<Order> {
        self.notes = text;
        self.revoke()
    }
    pub fn safety_started(&mut self) {
        self.safety = true;
        self.cancel()
    }
    pub fn safety_finished(&mut self, blocked: bool) -> Vec<Order> {
        self.safety = false;
        if blocked { self.stop() } else { vec![] }
    }
    /// Engine owns question IDs, expiry and the actual human response.
    pub fn confirmation_started(&mut self) {
        self.confirming = true;
        self.cancel()
    }
    pub fn confirmation_finished(&mut self, yes: bool) -> Vec<Order> {
        if std::mem::take(&mut self.confirming) && !yes {
            self.stop()
        } else {
            vec![]
        }
    }
    /// Feed labels and ordinary replies here, excluding drawn @label text.
    pub fn report(&mut self, text: &str, reply: bool, now: Instant) {
        self.progress.observe(text, reply, now)
    }
    pub fn record(&mut self, request: &Request, succeeded: bool) {
        self.progress.record(request, succeeded)
    }
    pub fn due(&self, now: Instant) -> bool {
        self.state == State::Running
            && !self.safety
            && !self.confirming
            && self.pending.is_none()
            && self.last.is_none_or(|t| {
                now.duration_since(t)
                    >= Duration::from_secs(if self.progress.unread > 0 { 5 } else { 15 })
            })
    }
    /// Called after ready, only with a fresh frame that actually left the link.
    pub fn see(&mut self, picture: &Picture, epoch: u64, now: Instant) -> Option<Review> {
        if !self.due(now) || picture.epoch != epoch {
            return None;
        }
        let start = *self.started.get_or_insert(now);
        let context = json!({"platform":"Linux X11","session_context":self.instructions,"session_notes":self.notes,
            "elapsed_seconds":now.duration_since(start).as_secs(),"task":{
                "goal":self.goal,"updates":self.updates,"memory":self.memory,
                "directive":self.directive.as_ref().map(|d|d.context(now)),
                "last_message":self.message.as_ref().map(|d|d.context(now)),
                "waiting_for_user":null,"progress":self.progress.context(now)}});
        let cancel = CancellationToken::new();
        self.pending = Some(cancel.clone());
        self.last = Some(now);
        Some(Review {
            cancel,
            picture: picture.clone(),
            context,
            exchange: self.exchange.clone(),
            active: self.directive.is_some(),
            unread: self.progress.unread,
            owner: self.authority.clone(),
        })
    }

    pub fn apply(&mut self, result: Reviewed, epoch: u64) -> Vec<Order> {
        if result.cancel.is_cancelled() || !Arc::ptr_eq(&result.owner, &self.authority) {
            return vec![];
        }
        self.pending = None;
        if result.epoch != epoch {
            self.last = None;
            return vec![];
        }
        let Some(call) = result.call else {
            return self.pause();
        };
        if matches!(call.order, Some(Order::Finished(_))) && self.progress.unread > result.unread {
            self.last = None;
            return vec![];
        }
        self.progress.unread -= result.unread;
        if !call.memory.trim().is_empty() {
            self.memory = call.memory
        }
        self.exchange = call.exchange;
        let Some(order) = call.order else {
            return vec![];
        };
        // Repeating an accepted directive can make the operator repeat a completed action.
        let duplicate = match &order {
            Order::Directive(text) => self
                .directive
                .as_ref()
                .is_some_and(|d| d.accepted && d.text == *text),
            Order::Message(text) => self
                .message
                .as_ref()
                .is_some_and(|d| d.accepted && d.text == *text),
            _ => false,
        };
        if duplicate {
            return vec![];
        }
        let mut orders = match &order {
            Order::Directive(text) => {
                self.authority = Arc::new(());
                self.progress.number += 1;
                self.directive = Some(Dispatch::new(text));
                self.message = None;
                vec![]
            }
            Order::Message(text) => {
                self.message = Some(Dispatch::new(text));
                vec![]
            }
            Order::Ask(q) => {
                self.state = State::Asking(q.clone());
                self.revoke()
            }
            Order::Finished(_) => self.stop(),
            Order::Hold => unreachable!(),
        };
        orders.push(order);
        orders
    }
}
impl Drop for Planner {
    fn drop(&mut self) {
        self.cancel()
    }
}

#[cfg(test)]
mod tests;
