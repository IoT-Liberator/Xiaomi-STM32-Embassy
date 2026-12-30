//! Reference observations from independently seeded controllers.
use super::*;

#[test]
fn the_two_filter_domains_keep_their_own_rounding_and_units() {
    for profile in [&MB4, &MB4A] {
        for (minutes, life, hours) in [
            (0, 100, 0),
            (1049, 100, 17),
            (1050, 100, 17),
            (1051, 99, 17),
            (3600, 98, 60),
            (90000, 57, 1500),
            (210000, 0, 3500),
            (360000, 0, 6000),
        ] {
            let mut unit = Appliance::with_segments(profile);
            unit.restore_filter(minutes * 60);
            assert_eq!(unit.read_numeric(4, 1), Ok(Int(life)));
            assert_eq!(unit.read_numeric(4, 3), Ok(Int(hours)));
            assert!(unit.action(4, 1).is_err());
            assert_eq!(unit.filter_checkpoint(minutes * 60), None);
        }
    }
    for (seconds, life, days, left) in [
        (u32::MAX, 0, 1000, 0),
        (0, 100, 0, 291),
        (3599, 100, 0, 291),
        (3600, 99, 0, 291),
        (69 * 3600, 99, 2, 289),
        (70 * 3600, 98, 2, 289),
        (698 * 3600, 90, 29, 262),
        (699 * 3600, 89, 29, 262),
        (3492 * 3600, 50, 145, 146),
        (3493 * 3600, 49, 145, 146),
        (86400, 99, 1, 290),
        (360000, 98, 4, 287),
        (2520000, 89, 29, 262),
        (25200000, 0, 291, 0),
    ] {
        let mut unit = Appliance::with_segments(&RMB1);
        unit.restore_filter(seconds);
        assert_eq!(unit.read_numeric(4, 1), Ok(Int(life)));
        assert_eq!(unit.read_numeric(4, 3), Ok(Int(days)));
        assert_eq!(unit.read_numeric(4, 4), Ok(Int(left)));
        assert_eq!(unit.filter_checkpoint(seconds), None);
        unit.action(4, 1).unwrap();
        unit.restore_filter(seconds);
        assert_eq!(unit.read_numeric(4, 1), Ok(Int(100)));
        if seconds != 0 {
            assert_eq!(unit.filter_checkpoint(seconds), Some(0));
        }
    }
}

#[test]
fn wear_follows_drive_and_checkpoints_do_not_rewrite_each_tick() {
    for profile in [&MB4, &MB4A, &RMB1] {
        let mut unit = running(profile);
        let mut inputs = PolledInputs::new(false);
        unit.restore_filter(3599);
        for ms in 0..=1200 {
            inputs.drive_hz(&mut unit, ms, (ms / 2) % 2 == 0);
        }
        assert_eq!(unit.filter_checkpoint(3599), None);
        unit.contact(true);
        assert_eq!(unit.filter_checkpoint(3599), Some(3600));
        for ms in 1201..=4500 {
            assert_eq!(inputs.drive_hz(&mut unit, ms, false), 0);
        }
        assert_eq!(unit.filter_checkpoint(3599), Some(3600));
    }
}

#[test]
fn exhausted_minute_counters_cannot_wrap_to_a_new_filter() {
    for profile in [&MB4, &MB4A] {
        let mut unit = Appliance::with_segments(profile);
        for seconds in [2_147_483_700, u32::MAX] {
            unit.restore_filter(seconds);
            assert_eq!(unit.read_numeric(4, 1), Ok(Int(0)));
            assert_eq!(unit.filter_checkpoint(seconds), None);
        }
    }
}
