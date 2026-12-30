//! Loopback-only Skydive fixture. Each accepted offer consumes one script.
#[path = "../../../tests/support/issuer.rs"]
mod issuer;
mod live;
pub use live::live;
mod desktop;
pub use desktop::desktop;
mod peer;
mod report;
mod scenes;
mod server;
mod session;
#[cfg(test)]
mod tests;
pub mod window;

pub use report::Report;
pub use scenes::{SCENES, Step, scene};
pub use server::{Fault, Server, Settings};
