//! Input qualification and direct serial actions.
use panel_service::{KeyInput, SerialGestures};
use purifier_core::button::{ButtonConfig, Press};
use purifier_ui::{Edge, Effect};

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
fn serial_events_use_only_the_supplied_policy_and_require_consecutive_samples() {
    let mut gestures = SerialGestures::default();
    let policy = |id| match id {
        1..=4 => Some(Effect::NextMode),
        5 => Some(Effect::NextBrightness),
        _ => None,
    };
    for id in 1..=4 {
        assert_eq!(
            gestures.accept(true, Some(id), policy),
            Some(Effect::NextMode)
        );
    }
    for (enabled, id) in [
        (false, Some(5)),
        (true, None),
        (true, Some(6)),
        (true, Some(2)),
    ] {
        for _ in 0..7 {
            assert_eq!(gestures.accept(true, Some(5), policy), None);
        }
        assert_eq!(gestures.accept(enabled, id, |_| None), None);
    }
    for _ in 0..7 {
        assert_eq!(gestures.accept(true, Some(5), policy), None);
    }
    assert_eq!(
        gestures.accept(true, Some(5), policy),
        Some(Effect::NextBrightness)
    );
    assert_eq!(gestures.accept(false, Some(1), policy), None);
}
