//! Showing and hiding the small windows. X keeps the last picture of a hidden window and shows
//! it for a frame when the window comes back, so a window goes empty before it hides.
use rune::{OverlayHandle, Tx};

pub trait Curtain: 'static {
    /// While this is true the view draws nothing.
    fn shut(&mut self) -> &mut bool;
}

/// Changes the window and shows it. What is new in it plays its entrance.
pub fn open<T: Curtain>(
    window: &OverlayHandle<T>,
    change: impl FnOnce(&mut T, &mut Tx) + Send + 'static,
) {
    // Queue visibility on the UI thread with the change. A previous close can still
    // finish presenting while this update waits, and its hide must come first.
    let show = window.clone();
    window.update(move |s, tx| {
        *s.shut() = false;
        change(s, tx);
        tx.animated();
        show.show()
    });
}

/// Draws nothing any more. The window stays, and clicks go through it.
pub fn empty<T: Curtain>(window: &OverlayHandle<T>) {
    window.update(|s, tx| {
        *s.shut() = true;
        tx.instant()
    })
}

pub fn close<T: Curtain>(window: &OverlayHandle<T>) {
    empty(window);
    let hide = window.clone();
    window.after_presented(move |s, _, _| {
        // It may have opened again in the meantime.
        if *s.shut() {
            hide.hide()
        }
    })
}

#[cfg(test)]
#[test]
fn a_late_hide_cannot_cover_a_new_notice() {
    let (queue, window) = OverlayHandle::pending();
    let mut notice = crate::notice::Notice::new(std::sync::mpsc::channel().0);
    let mut tx = Tx::default();
    let apply = |notice: &mut crate::notice::Notice, tx: &mut Tx| {
        for update in queue.updates.lock().unwrap().take() {
            update(notice, tx);
        }
    };
    window.show();
    let shown = queue.core.requests.lock().unwrap().visibility.take();
    assert!(shown.is_some());
    close(&window);
    apply(&mut notice, &mut tx);
    // The new notice arrives between drawing the empty frame and presenting it.
    open(&window, |_, _| {});
    for presented in queue.after_presented.lock().unwrap().take() {
        presented(&mut notice, rune::PresentedOutcome::Discarded, &mut tx);
    }
    apply(&mut notice, &mut tx);
    assert!(!notice.shut);
    assert_eq!(queue.core.requests.lock().unwrap().visibility, shown);
}
