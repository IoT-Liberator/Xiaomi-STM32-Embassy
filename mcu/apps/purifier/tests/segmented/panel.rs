//! Change only the physical GPIO serializer. The RAM contents, brightness,
//! blank screen, Identify sequence and sampled controls belong to the product.
use super::*;
use purifier_boards::{PanelBus, Pin::Pb, SegmentPins};
use purifier_profiles::{
    Board, Product,
    boards::{MB4_BOARD, RMB1_BOARD, Routing},
    catalogue::{mb4, rmb1},
};

// Add or remove just the strobe. The normal binder validates the two
// synthetic routes, including exclusive ownership of the extra GPIO.
static COLUMNS_ON_STROBE: BoardProfile = BoardProfile::bind(&Product {
    board: &Board {
        routing: Routing::Segment(&SegmentPins {
            panel: Some(PanelBus::gpio_lsb_first(Pb(8), Pb(9), Pb(15))),
            ..MB4.pins
        }),
        ..MB4_BOARD
    },
    ..mb4::PRODUCT
});
static CLIMATE_ON_TWO_WIRES: BoardProfile = BoardProfile::bind(&Product {
    board: &Board {
        routing: Routing::Segment(&SegmentPins {
            panel: Some(PanelBus::gpio_msb_first(Pb(7), Pb(11))),
            ..RMB1.pins
        }),
        ..RMB1_BOARD
    },
    ..rmb1::PRODUCT
});

#[test]
fn replacing_only_the_bus_preserves_the_panel() {
    for (original, replacement) in [(&MB4, &COLUMNS_ON_STROBE), (&RMB1, &CLIMATE_ON_TWO_WIRES)] {
        let old = original.display_bus().unwrap();
        let new = replacement.display_bus().unwrap();
        assert_eq!((old.clock, old.data), (new.clock, new.data));
        assert_ne!(old.strobe, new.strobe);
        let mut a = Appliance::with_segments(original);
        let mut b = Appliance::with_segments(replacement);
        assert_eq!(a.display(), b.display());
        for unit in [&mut a, &mut b] {
            unit.sample_feedback(137, 0);
            unit.write_numeric(91, 21, Int(2)).unwrap();
        }
        assert_eq!(a.display(), b.display());
        for unit in [&mut a, &mut b] {
            unit.sample_feedback(637, 0);
        }
        assert_eq!(a.display(), b.display());
        for unit in [&mut a, &mut b] {
            unit.sample_feedback(2137, 0);
            unit.write_numeric(2, 1, Bool(true)).unwrap();
            unit.particles(Some((2137, 123)));
            unit.environment(Some((22, 47)));
        }
        for mode in [0, 1, 2] {
            for unit in [&mut a, &mut b] {
                unit.write_numeric(2, 4, Int(mode)).unwrap();
            }
            assert_eq!(a.display(), b.display());
        }
        for unit in [&mut a, &mut b] {
            unit.release(1, 100);
        }
        assert_eq!(a.settings(), b.settings());
        assert_eq!(a.display(), b.display());
    }
}

#[test]
fn the_map_selects_symbols_without_changing_brightness_or_transport() {
    use purifier_profiles::segments::{PARTICLES, PARTICLES_AND_CLIMATE, SegmentPanel};
    static COLUMNS: BoardProfile = BoardProfile {
        panel: Some(SegmentPanel {
            map: PARTICLES.map,
            ..PARTICLES_AND_CLIMATE
        }),
        ..RMB1
    };
    let mut unit = running(&COLUMNS);
    assert_eq!(COLUMNS.display_bus(), RMB1.display_bus());
    assert_eq!(unit.settings().brightness, 2);
    unit.environment(Some((22, 47)));
    unit.set_cloud(true);
    unit.particles(Some((1, 123)));
    let frame = unit.display().unwrap();
    // Segment columns for 123, plus the Auto and cloud annunciators.
    assert_eq!(frame.ram, [6, 0, 7, 0, 5, 0, 14, 0, 2, 0, 0, 0, 14, 0]);
    assert!(frame.on);
    assert_eq!(frame.level, 3);
    unit.write_numeric(13, 2, Int(0)).unwrap();
    let dark = unit.display().unwrap();
    assert!(dark.on);
    assert_eq!(dark.ram, [0; 14]);
    unit.write_numeric(91, 21, Int(1)).unwrap();
    let identify = unit.display().unwrap();
    assert_eq!(identify.ram, [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 7, 0]);
    assert_eq!(identify.level, 3);
}

#[test]
fn brightness_and_blanking_can_change_without_moving_a_digit() {
    use purifier_profiles::segments::{Blanking, Intensity, PARTICLES, SegmentPanel};
    static DIMMER: BoardProfile = BoardProfile {
        panel: Some(SegmentPanel {
            intensity: Intensity::TwoSteps,
            ..PARTICLES
        }),
        ..MB4
    };
    static KEEP_ENABLED: BoardProfile = BoardProfile {
        panel: Some(SegmentPanel {
            blanking: Blanking::Clear,
            ..PARTICLES
        }),
        ..MB4
    };
    let mut expected = running(&MB4);
    expected.particles(Some((42, 456)));
    for (board, brightness, lit, blank_on) in [(&DIMMER, 2, 3, false), (&KEEP_ENABLED, 8, 7, true)]
    {
        let mut unit = running(board);
        unit.particles(Some((42, 456)));
        assert_eq!(unit.settings().brightness, brightness);
        let frame = unit.display().unwrap();
        assert_eq!(frame.ram, expected.display().unwrap().ram);
        assert_eq!(frame.level, lit);
        for next in [if brightness == 2 { 1 } else { 3 }, 0, brightness] {
            assert!(unit.release(1, 30));
            assert_eq!(unit.settings().brightness, next);
            if next == 0 {
                let frame = unit.display().unwrap();
                assert_eq!(frame.on, blank_on);
                assert_eq!(frame.ram, [0; 14]);
            }
        }
    }
}

fn press(unit: &mut Appliance<Numeric>, key: usize, duration: u64) -> bool {
    let mut down = [false; 2];
    down[key] = true;
    assert!(!unit.sample_keys(10, down));
    unit.sample_keys(10 + duration, [false; 2])
}

#[test]
fn taps_holds_and_lock_actions_use_the_exact_edges() {
    for board in [&MB4, &MB4A, &RMB1] {
        for key in [0, 1] {
            for (elapsed, accepted) in [(29, false), (30, true), (1999, true), (2000, false)] {
                let mut unit = running(board);
                let before = unit.settings();
                let action = press(&mut unit, key, elapsed);
                let stop = board == &MB4 && key == 0 && elapsed == 2000;
                assert_eq!(action, accepted || stop);
                assert_eq!(
                    unit.feedback(before, false, true, false, action).is_some(),
                    action
                );
                if stop {
                    assert!(!unit.settings().power);
                }
                if !action {
                    assert_eq!(unit.settings(), before);
                }
            }
        }
    }
    for (duration, toggles) in [(4999, false), (5000, true), (5001, true)] {
        let mut unit = running(&MB4A);
        assert!(!unit.sample_keys(0, [false, true]));
        assert!(!unit.sample_keys(duration, [false, true]));
        assert_eq!(unit.sample_keys(duration, [false; 2]), toggles);
        assert_eq!(unit.settings().child_lock, toggles);
    }
}

#[test]
fn each_key_keeps_its_own_clock_and_mute_only_suppresses_the_note() {
    let mut unit = running(&MB4);
    unit.write_numeric(6, 1, Bool(false)).unwrap();
    let before = unit.settings();
    assert!(!unit.sample_keys(0, [true, false]));
    assert!(!unit.sample_keys(1980, [true, true]));
    assert!(unit.sample_keys(1999, [false, true]));
    assert_eq!(unit.settings().mode, Mode::Sleep);
    assert_eq!(unit.settings().brightness, 8);
    assert!(unit.sample_keys(2010, [false, false]));
    assert_eq!(unit.settings().brightness, 3);
    assert!(unit.feedback(before, false, true, false, true).is_none());
}

#[test]
fn a_new_tap_window_does_not_change_the_lock_or_the_wiring() {
    use purifier_boards::KeyLayout;
    static CUSTOM: BoardProfile = BoardProfile {
        key_layout: KeyLayout {
            min_tap_ms: 60,
            tap_end_ms: 300,
            ..KeyLayout::MODE_WITH_LOCK
        },
        ..MB4A
    };
    assert_eq!(CUSTOM.pins, MB4A.pins);
    for (duration, tap, toggle) in [
        (59, false, false),
        (60, true, false),
        (299, true, false),
        (300, false, false),
        (4999, false, false),
        (5000, false, true),
    ] {
        let mut unit = running(&CUSTOM);
        assert_eq!(press(&mut unit, 1, duration), tap || toggle);
        assert_eq!(unit.settings().mode == Mode::Sleep, tap);
        assert_eq!(unit.settings().child_lock, toggle);
    }
}

#[test]
fn climate_digits_and_identify_have_independent_ram_expectations() {
    let mut unit = running(&CLIMATE_ON_TWO_WIRES);
    unit.set_cloud(true);
    unit.particles(Some((1, 123)));
    unit.environment(Some((22, 47)));
    // Decimal digits 123, 22 and 47. Bit 7 of the hundreds digit means Auto.
    let frame = unit.display().unwrap();
    assert_eq!(
        frame.ram,
        [7, 0, 0x66, 0, 0x5b, 0, 0x5b, 0, 0x4f, 0, 0x5b, 0, 0x86, 0]
    );
    assert_eq!(frame.level, 3);
    unit.write_numeric(91, 21, Int(1)).unwrap();
    let identify = unit.display().unwrap();
    assert_eq!(
        identify.ram,
        [0, 0, 0, 0, 0, 0, 0, 0, 0x40, 0, 0x40, 0, 0x40, 0]
    );
    assert_eq!(identify.level, 3);
}

#[test]
fn a_new_gesture_map_changes_neither_the_display_bus_nor_the_ram_mapping() {
    static ALTERNATE: BoardProfile = BoardProfile {
        key_layout: MB4A.key_layout,
        ..MB4
    };
    let mut original = running(&MB4);
    let mut alternate = running(&ALTERNATE);
    for unit in [&mut original, &mut alternate] {
        unit.particles(Some((1, 419)));
    }
    assert_eq!(MB4.display_bus(), ALTERNATE.display_bus());
    assert_eq!(original.display(), alternate.display());
    assert!(press(&mut original, 1, 30));
    assert!(press(&mut alternate, 1, 30));
    assert_eq!(original.settings().brightness, 3);
    assert_eq!(original.settings().mode, Mode::Auto);
    assert_eq!(alternate.settings().brightness, 8);
    assert_eq!(alternate.settings().mode, Mode::Sleep);
}
