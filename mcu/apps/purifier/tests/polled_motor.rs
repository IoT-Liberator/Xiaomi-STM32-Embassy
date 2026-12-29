//! Exercise the motor path with the same ordering as a complete control pass.
use miot_session::{
    Properties,
    Value::{Bool, Int},
};
use purifier::{Appliance, PolledInputs, SegmentPanel};
use purifier_boards::{BoardProfile, MB4, MB4A, RMB1};

fn favorite(profile: &'static BoardProfile) -> (Appliance<SegmentPanel>, PolledInputs) {
    let mut unit = Appliance::with_segments(profile);
    let mut inputs = PolledInputs::new(false);
    assert_eq!(inputs.drive_hz(&mut unit, 0, false), 0);
    unit.write_numeric(2, 1, Bool(true)).unwrap();
    unit.write_numeric(2, 4, Int(2)).unwrap();
    assert_ne!(inputs.drive_hz(&mut unit, 0, false), 0);
    (unit, inputs)
}

#[test]
fn a_late_edge_cannot_hide_a_lost_polling_window() {
    for profile in [&MB4, &MB4A, &RMB1] {
        let (mut unit, mut inputs) = favorite(profile);
        assert_eq!(inputs.drive_hz(&mut unit, 6001, true), 0);
        unit.write_numeric(2, 1, Bool(true)).unwrap();
        assert_eq!(inputs.drive_hz(&mut unit, 7000, false), 0);
        unit.release(0, 100);
        assert_ne!(inputs.drive_hz(&mut unit, 7100, false), 0);
        assert_eq!(inputs.drive_hz(&mut unit, 7099, true), 0);
    }
}

#[test]
fn stopping_cannot_erase_the_time_spent_running_without_pulses() {
    for profile in [&MB4, &MB4A, &RMB1] {
        let (mut unit, mut inputs) = favorite(profile);
        unit.contact(true);
        assert_eq!(inputs.drive_hz(&mut unit, 3000, false), 0);
        // A coasting edge counts for radio RPM, never for stall recovery.
        assert_eq!(inputs.drive_hz(&mut unit, 3600, true), 0);
        unit.contact(false);
        unit.write_numeric(2, 1, Bool(true)).unwrap();
        assert_ne!(inputs.drive_hz(&mut unit, 4000, false), 0);
        assert_ne!(inputs.drive_hz(&mut unit, 7000, false), 0);
        assert_eq!(inputs.drive_hz(&mut unit, 7001, false), 0);
    }
}

#[test]
fn a_stop_has_priority_over_the_interval_between_running_changes() {
    for (profile, full, sleep) in [(&MB4, 500, 97), (&MB4A, 500, 97), (&RMB1, 474, 105)] {
        let (mut unit, mut inputs) = favorite(profile);
        unit.write_numeric(2, 4, Int(1)).unwrap();
        assert_eq!(inputs.drive_hz(&mut unit, 499, true), full);
        assert_eq!(inputs.drive_hz(&mut unit, 500, false), sleep);
        unit.contact(true);
        assert_eq!(inputs.drive_hz(&mut unit, 501, false), 0);
    }
}
