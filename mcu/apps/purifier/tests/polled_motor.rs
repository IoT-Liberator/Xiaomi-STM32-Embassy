//! Exercise the motor path with the same ordering as a complete control pass.
use miot_session::{
    Properties,
    Value::{Bool, Int},
};
use purifier::{Appliance, Numeric, Polling};
use purifier_boards::{BoardProfile, MB4, MB4A, RMB1};

fn favorite(profile: &'static BoardProfile) -> (Appliance<Numeric>, Polling) {
    let mut unit = Appliance::with_segments(profile);
    let mut inputs = Polling::new(false);
    assert_eq!(inputs.drive_hz(&mut unit, 0, false, true), 0);
    unit.write_numeric(2, 1, Bool(true)).unwrap();
    unit.write_numeric(2, 4, Int(2)).unwrap();
    assert_ne!(inputs.drive_hz(&mut unit, 0, false, true), 0);
    (unit, inputs)
}

#[test]
fn a_late_edge_cannot_hide_a_lost_polling_window() {
    for profile in [&MB4, &MB4A, &RMB1] {
        let (mut unit, mut inputs) = favorite(profile);
        assert_eq!(inputs.drive_hz(&mut unit, 6001, true, true), 0);
        unit.write_numeric(2, 1, Bool(true)).unwrap();
        assert_eq!(inputs.drive_hz(&mut unit, 7000, false, true), 0);
        unit.release(0, 100);
        assert_ne!(inputs.drive_hz(&mut unit, 7100, false, true), 0);
        assert_eq!(inputs.drive_hz(&mut unit, 7099, true, true), 0);
    }
}

#[test]
fn stopping_cannot_erase_the_time_spent_running_without_pulses() {
    for profile in [&MB4, &MB4A, &RMB1] {
        let (mut unit, mut inputs) = favorite(profile);
        unit.contact(true);
        assert_eq!(inputs.drive_hz(&mut unit, 3000, false, true), 0);
        // A coasting edge counts for radio RPM, never for stall recovery.
        assert_eq!(inputs.drive_hz(&mut unit, 3600, true, true), 0);
        unit.contact(false);
        unit.write_numeric(2, 1, Bool(true)).unwrap();
        assert_ne!(inputs.drive_hz(&mut unit, 4000, false, true), 0);
        assert_ne!(inputs.drive_hz(&mut unit, 7000, false, true), 0);
        assert_eq!(inputs.drive_hz(&mut unit, 7001, false, true), 0);
    }
}

#[test]
fn a_stop_has_priority_over_the_interval_between_running_changes() {
    for (profile, full, sleep) in [(&MB4, 500, 97), (&MB4A, 500, 97), (&RMB1, 474, 105)] {
        let (mut unit, mut inputs) = favorite(profile);
        unit.write_numeric(2, 4, Int(1)).unwrap();
        assert_eq!(inputs.drive_hz(&mut unit, 499, true, true), full);
        assert_eq!(inputs.drive_hz(&mut unit, 500, false, true), sleep);
        unit.contact(true);
        assert_eq!(inputs.drive_hz(&mut unit, 501, false, true), 0);
    }
}

#[test]
fn requests_in_the_same_timer_step_do_not_restart_the_speed_interval() {
    for profile in [&MB4, &MB4A] {
        let (mut unit, mut inputs) = favorite(profile);
        unit.write_numeric(9, 3, Int(2003)).unwrap();
        assert_eq!(inputs.drive_hz(&mut unit, 500, true, true), 500);
        // 2003 RPM uses the same clock as 2000. A real change is due now,
        // not 500 ms after the wire-level change within that one step.
        unit.write_numeric(9, 3, Int(2004)).unwrap();
        assert_eq!(inputs.drive_hz(&mut unit, 501, false, true), 501);
    }
}

#[test]
fn polling_uses_one_edge_stream_for_both_coasting_rpm_and_the_stall_deadline() {
    for profile in [&MB4, &MB4A, &RMB1] {
        let (mut unit, mut inputs) = favorite(profile);
        for ms in 1..=1000 {
            inputs.drive_hz(&mut unit, ms, ms <= 450 && ms % 2 == 1, true);
        }
        assert_eq!(unit.read_numeric(9, 1), Ok(Int(900)));
        unit.contact(true);
        assert_eq!(inputs.drive_hz(&mut unit, 1001, false, true), 0);
        for ms in 1002..=2000 {
            inputs.drive_hz(&mut unit, ms, ms <= 1089 && ms % 2 == 1, true);
        }
        assert_eq!(unit.read_numeric(9, 1), Ok(Int(176)));
        assert!(!unit.motor_latched());
        unit.contact(false);
        unit.write_numeric(2, 1, Bool(true)).unwrap();
        assert_ne!(inputs.drive_hz(&mut unit, 2001, false, true), 0);
        // The last rising edge during drive was at 449 ms. Coasting
        // tachometer edges must not erase the 552 ms already consumed.
        assert_ne!(inputs.drive_hz(&mut unit, 7449, false, true), 0);
        assert_eq!(inputs.drive_hz(&mut unit, 7450, false, true), 0);
        assert!(unit.motor_latched());
    }
}

#[test]
fn the_board_calibration_owns_the_safety_range_and_tachometer_scale() {
    // Synthetic electronics with the same direct-RPM host protocol.
    static FIXTURE: BoardProfile = BoardProfile {
        motor_limits: RMB1.motor_limits,
        pins: purifier_boards::SegmentPins {
            pulses_per_rev: 30,
            ..MB4.pins
        },
        ..MB4
    };
    let (mut unit, mut inputs) = favorite(&FIXTURE);
    assert_eq!(unit.read_numeric(9, 3), Ok(Int(2000)));
    for ms in 1..=1000 {
        assert_eq!(
            inputs.drive_hz(&mut unit, ms, ms <= 450 && ms % 2 == 1, true),
            474
        );
    }
    assert_eq!(unit.read_numeric(9, 1), Ok(Int(450)));
}
