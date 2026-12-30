//! What the parts of Othersky say to each other. Types only: no input, output, threads or clocks,
//! except for the log that every part shares.
pub mod app;
pub mod command;
pub mod desktop;
pub mod engine;
pub mod frame;
pub mod limits;
pub mod log;
pub mod settings;

pub use app::*;
pub use command::*;
pub use desktop::*;
pub use engine::*;
pub use frame::*;
pub use limits::*;
pub use settings::*;
