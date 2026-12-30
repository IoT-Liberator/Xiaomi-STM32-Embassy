//! Timestamped samples and settings shared by OLED and segment inputs.
use purifier_core::{
    Controller, Mode, Settings,
    panel::{Effect, Event, Press},
};

#[test]
fn the_same_clock_measures_taps_with_or_without_a_chord() {
    for pair in [None, Some(3)] {
        let mut key = Press::Cancelled;
        assert_eq!(key.sample(pair, 1, 0), None);
        assert_eq!(key.sample(pair, 0, 100), None);
        assert_eq!(key.sample(pair, 1, 150), Some(Event::Start));
        assert_eq!(key.sample(pair, 1, 178), Some(Event::Held(28)));
        assert_eq!(
            key.sample(pair, 0, 180),
            Some(Event::Released {
                mask: 1,
                elapsed: 30
            })
        );
        assert_eq!(key.sample(pair, 0, 185), None);
    }
}

#[test]
fn a_chord_restarts_the_clock_and_consumes_both_releases() {
    let mut keys = Press::Released;
    assert_eq!(keys.sample(Some(3), 1, 10), Some(Event::Start));
    assert_eq!(keys.sample(Some(3), 3, 110), Some(Event::Start));
    assert_eq!(
        keys.sample(Some(3), 2, 5110),
        Some(Event::Released {
            mask: 3,
            elapsed: 5000
        })
    );
    assert_eq!(keys.sample(Some(3), 0, 5200), None);
    assert_eq!(keys.sample(None, 3, 5300), None);
    assert_eq!(keys.sample(None, 2, 5400), None);
    assert_eq!(keys.sample(None, 0, 5500), None);
}

#[test]
fn settings_are_applied_in_input_order() {
    let mut ctl = Controller::new(Settings::FACTORY, None);
    for effect in [
        Effect::SetPower(true),
        Effect::NextMode,
        Effect::ChildLock(true),
    ] {
        assert_eq!(effect.apply(&mut ctl), Ok(()));
    }
    assert!(ctl.settings().power);
    assert_eq!(ctl.settings().mode, Mode::Sleep);
    assert!(ctl.settings().child_lock);
}
