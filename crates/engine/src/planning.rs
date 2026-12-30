use crate::work::Context;
use othersky_core::*;
use othersky_planner::{Order, Planner, Reviewed, Stamp, State};
use tokio::time::Instant;

#[derive(Default)]
pub(crate) struct Planning {
    current: Option<Planner>,
    retried: bool,
}
impl Planning {
    pub fn busy(&self) -> bool {
        self.current
            .as_ref()
            .is_some_and(|p| matches!(p.state(), State::Running | State::Asking(_)))
    }
    pub fn stamp(&self) -> Option<Stamp> {
        self.current.as_ref().map(Planner::stamp)
    }
    pub fn allows(&self, stamp: &Option<Stamp>, r: &Request) -> bool {
        match (&self.current, stamp) {
            (Some(p), Some(s)) => p.allows(s, r),
            (None, None) => true,
            _ => matches!(
                r,
                Request::CancelAsk(_) | Request::Act(Action::Release(_)) | Request::Hangup
            ),
        }
    }
    pub fn goal(&mut self, text: String, ctx: &mut Context) -> Result<(), Trouble> {
        self.retried = false;
        let orders = if let Some(p) = &mut self.current {
            p.correct(&text)
        } else {
            self.current = Some(Planner::plan(text, ctx.options));
            vec![]
        };
        self.dispatch(orders, ctx)
    }
    pub fn stop(&mut self, ctx: &mut Context) {
        if let Some(mut p) = self.current.take() {
            p.stop();
            (ctx.emit)(Event::Plan(Plan::default()))
        }
    }
    pub fn see(&mut self, image: &Picture, ctx: &mut Context) {
        if let Some(p) = &mut self.current
            && let Some(review) = p.see(image, image.epoch, Instant::now().into_std())
        {
            ctx.account.review(review, ctx.inbox.clone())
        }
    }
    pub fn reviewed(&mut self, result: Reviewed, epoch: u64, ctx: &mut Context) -> Vec<Order> {
        let Some(p) = &mut self.current else {
            return vec![];
        };
        let running = matches!(p.state(), State::Running);
        let orders = p.apply(result, epoch);
        if running && matches!(p.state(), State::Paused) {
            if self.retried {
                (ctx.emit)(Event::Trouble(Trouble::PlanPaused))
            } else {
                self.retried = true;
                p.resume()
            }
        } else if running {
            self.retried = false
        }
        orders
    }
    pub fn dispatch(&mut self, orders: Vec<Order>, ctx: &mut Context) -> Result<(), Trouble> {
        let Some(p) = &mut self.current else {
            return Ok(());
        };
        let mut status = p.status();
        for order in orders {
            if let Order::Finished(s) = &order {
                status.step = s.clone()
            }
            if let Some(text) = order.typed() {
                let (id, msg) = othersky_wire::typed(&text);
                ctx.send(msg)?;
                p.sent(&order, id, Instant::now().into_std());
            }
        }
        (ctx.emit)(Event::Plan(status));
        if matches!(p.state(), State::Stopped) {
            self.current = None
        }
        Ok(())
    }
    pub fn accepted(&mut self, id: &str) {
        if let Some(p) = &mut self.current {
            p.accepted(id)
        }
    }
    pub fn confirmation(&mut self, started: bool) {
        if let Some(p) = &mut self.current {
            if started {
                p.confirmation_started()
            } else {
                p.confirmation_finished(true);
            }
        }
    }
    pub fn safety(&mut self, started: bool) {
        if let Some(p) = &mut self.current {
            if started {
                p.safety_started()
            } else {
                p.safety_finished(false);
            }
        }
    }
    pub fn report(&mut self, text: &str, reply: bool) {
        if let Some(p) = &mut self.current {
            p.report(text, reply, Instant::now().into_std())
        }
    }
    pub fn record(&mut self, r: &Request, ok: bool) {
        if let Some(p) = &mut self.current {
            p.record(r, ok)
        }
    }
}
