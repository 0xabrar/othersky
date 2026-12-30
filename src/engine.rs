//! The app talks to one engine: the real one, or a pretend one for `--demo`.
mod demo;
use crate::{Bus, Msg, limits::Privacy};
use anyhow::Result;
use othersky_core::{Event, Intent, Options};
use std::{path::PathBuf, sync::Arc, sync::mpsc, thread};

pub enum Engine {
    Real(othersky_engine::Engine),
    Demo(mpsc::Sender<Intent>, Option<thread::JoinHandle<()>>),
}
impl Engine {
    pub fn start(state_dir: PathBuf, options: Options, limits: Privacy, bus: Bus) -> Result<Self> {
        let events = move |event| emit(&bus, event);
        Ok(Self::Real(othersky_engine::Engine::start(
            state_dir,
            options,
            Arc::new(limits),
            events,
        )?))
    }
    pub fn demo(options: Options, bus: Bus) -> Self {
        let (input, rx) = mpsc::channel();
        Self::Demo(
            input,
            Some(thread::spawn(move || demo::run(rx, bus, options))),
        )
    }
    pub fn send(&self, intent: Intent) {
        match self {
            Self::Real(engine) => engine.send(intent),
            Self::Demo(input, _) => {
                let _ = input.send(intent);
            }
        }
    }
}
impl Drop for Engine {
    fn drop(&mut self) {
        self.send(Intent::Quit);
        if let Self::Demo(_, worker) = self
            && let Some(worker) = worker.take()
        {
            let _ = worker.join();
        }
    }
}
fn emit(bus: &Bus, event: Event) {
    let _ = bus.send(Msg::Event(event));
}
