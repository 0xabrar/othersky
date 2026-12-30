//! New keys for a shortcut, while the person presses them.
use super::*;

impl App {
    pub(super) fn stop_choosing(&mut self) {
        if self.choosing.take().is_some() {
            self.push(Do::StopListening);
            self.push(Do::ShowShortcuts([false; 2]))
        }
    }
    pub(super) fn show_choosing(&mut self) {
        if let Some(choosing) = self.choosing.clone() {
            self.push(Do::Recording(choosing))
        }
    }
    pub(super) fn pressed(&mut self, key: String, state: u16, down: bool) {
        let Some(choosing) = &mut self.choosing else {
            return;
        };
        let which = choosing.mute as usize;
        match choosing.key(key, down, state) {
            Step::Continue => self.show_choosing(),
            Step::Cancel => self.stop_choosing(),
            Step::Save(keys) => self.push(Do::Choose(which, keys)),
        }
    }
    pub(super) fn used_while_choosing(&mut self, which: usize) {
        match &mut self.choosing {
            Some(choosing) if choosing.mute as usize != which => {
                choosing.problem = used_here(which);
                self.show_choosing()
            }
            // The same keys again: they stay.
            _ => self.stop_choosing(),
        }
    }
}
