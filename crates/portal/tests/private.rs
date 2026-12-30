//! Run via tests/private.sh on a private bus with a fake desktop.
use othersky_portal::{Failure, Input, Shared};
use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

#[test]
#[ignore = "requires tests/private.sh"]
fn private_bus() {
    let mode = std::env::var("OTHERSKY_FAKE_PORTAL").unwrap();
    if mode == "drawn" {
        assert!(othersky_portal::draw_pointer());
        assert!(!othersky_portal::draw_pointer());
    }
    let asked = Arc::new(AtomicUsize::new(0));
    let count = asked.clone();
    let shared = Arc::new(Shared::default().when_it_asks(move || {
        count.fetch_add(1, Ordering::AcqRel);
    }));
    let hands = shared.clone();
    let first = thread::spawn(move || hands.open());
    let second = shared.open();
    let first = first.join().unwrap();
    // Only a remembered choice that is still good needs no question.
    let asked = asked.load(Ordering::Acquire);
    assert_eq!(asked, usize::from(mode != "same"), "{mode}");
    if mode == "refuse" {
        assert!(matches!(first, Err(Failure::Refused)) && matches!(second, Err(Failure::Refused)));
        return;
    }
    let a = first.unwrap();
    let b = second.unwrap();
    assert!(Arc::ptr_eq(&a, &b));
    assert_eq!(a.monitor.lock().unwrap().rect, [-640, 0, 640, 480]);
    assert!(matches!(*a.input.lock().unwrap(), Some(Input::View)));
    let start = Instant::now();
    while a.check().is_ok() && start.elapsed() < Duration::from_secs(3) {
        thread::sleep(Duration::from_millis(10))
    }
    assert_eq!(a.check(), Err(Failure::Closed));
}
