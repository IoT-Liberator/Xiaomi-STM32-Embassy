//! Input qualification and direct serial actions.
use purifier_core::button::{ButtonConfig, Press};
use purifier_ui::Edge;
use purifier_ui::panel::{KeyInput, SerialGestures};

#[test]
fn debounce_preserves_the_time_and_role_and_emits_no_long_press_edge() {
    let mut input = KeyInput::new(
        'A',
        ButtonConfig {
            debounce_ms: 10,
            long_press_ms: 2_000,
        },
    );
    for (time, level) in [(0, false), (10, false), (11, true), (12, false), (15, true)] {
        assert_eq!(input.sample(time, level), (None, None));
    }
    assert_eq!(
        input.sample(25, true),
        (
            Some(Edge {
                key: 'A',
                at_ms: 25,
                down: true
            }),
            None
        )
    );
    assert_eq!(input.sample(2025, true), (None, Some(Press::Long)));
    assert_eq!(input.sample(2040, false), (None, None));
    assert_eq!(
        input.sample(2050, false),
        (
            Some(Edge {
                key: 'A',
                at_ms: 2050,
                down: false
            }),
            None
        )
    );
}

#[test]
fn a_key_held_on_startup_never_generates_a_press() {
    let mut input = KeyInput::new(
        'B',
        ButtonConfig {
            debounce_ms: 0,
            long_press_ms: 2000,
        },
    );
    assert_eq!(input.sample(0, true), (None, None));
    assert_eq!(input.sample(3100, true), (None, None));
    assert_eq!(
        input.sample(3200, false),
        (
            Some(Edge {
                at_ms: 3200,
                key: 'B',
                down: false
            }),
            None
        )
    );
}

#[test]
fn the_fifth_gesture_needs_eight_consecutive_samples_and_the_others_one() {
    let mut gestures = SerialGestures::default();
    for id in 1..=4 {
        assert_eq!(gestures.qualify(true, Some(id)), Some(id));
    }
    for (enabled, id, result) in [
        (false, Some(5), None),
        (true, None, None),
        (true, Some(6), None),
        (true, Some(2), Some(2)),
    ] {
        for _ in 0..7 {
            assert_eq!(gestures.qualify(true, Some(5)), None);
        }
        assert_eq!(gestures.qualify(enabled, id), result);
    }
    for _ in 0..7 {
        assert_eq!(gestures.qualify(true, Some(5)), None);
    }
    assert_eq!(gestures.qualify(true, Some(5)), Some(5));
    assert_eq!(gestures.qualify(false, Some(1)), None);
}
