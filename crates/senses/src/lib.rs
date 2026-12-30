//! X11 screen capture and PulseAudio streams.
mod pixels;
mod screen;
pub use screen::{Look, Screen, Unplugged};
mod audio;
mod devices;
mod voice;
pub use audio::{ComputerSound, Microphone, Speaker, level};
pub use devices::{devices, watch_devices};
pub use voice::Voice;
