/// XKB keycodes. Modifiers and the window switcher let us leave a terminal.
pub(crate) fn roams(key: u8, held: impl Fn(u8) -> bool) -> bool {
    match key {
        37 | 50 | 62 | 64 | 105 | 108 | 133 => true,
        23 => [64, 108, 133].into_iter().any(held),
        _ => false,
    }
}

#[test]
fn only_window_switching_and_modifiers_roam() {
    for key in [37, 50, 62, 64, 105, 108, 133] {
        assert!(roams(key, |_| false));
        assert_eq!(roams(23, |k| k == key), matches!(key, 64 | 108 | 133));
    }
    for key in [23, 36, 38] {
        assert!(!roams(key, |_| false));
    }
    assert!(!roams(36, |_| true));
}
