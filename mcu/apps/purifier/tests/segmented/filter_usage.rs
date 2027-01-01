//! Reference observations from independently seeded controllers.
use super::*;

#[test]
fn a_lower_counter_needs_one_explicit_reset_even_on_the_seconds_record() {
    let mut unit = Appliance::with_segments(&RMB1);
    unit.restore_filter(3600);
    assert_eq!(unit.filter_checkpoint(7200), None);
    unit.action(4, 1).unwrap();
    assert_eq!(unit.filter_checkpoint(7200), Some(0));
    assert_eq!(unit.filter_checkpoint(7200), None);
    unit.action(4, 1).unwrap();
    assert_eq!(unit.filter_checkpoint(0), None);
    assert_eq!(unit.filter_checkpoint(7200), None);
}

#[test]
fn swapping_only_the_radio_cannot_reinterpret_the_counter() {
    use purifier_profiles::numeric;
    static MINUTES: BoardProfile = BoardProfile {
        protocol: &numeric::RMB1,
        ..MB4
    };
    static SECONDS: BoardProfile = BoardProfile {
        protocol: &numeric::MB4,
        ..RMB1
    };
    let mut minutes = Appliance::with_segments(&MINUTES);
    // CRC-protected minutes count from zero when the record is unavailable.
    // This radio still reports whole days and can request a filter change.
    assert_eq!(minutes.read_numeric(4, 3), Ok(Int(0)));
    minutes.action(4, 1).unwrap();
    minutes.restore_filter(86_400);
    assert_eq!(minutes.filter_checkpoint(86_400), Some(0));
    let mut seconds = Appliance::with_segments(&SECONDS);
    seconds.restore_filter(u32::MAX);
    assert_eq!(seconds.filter_checkpoint(1200), None);
    assert!(seconds.action(4, 1).is_err());
}

#[test]
fn the_same_filter_keeps_its_rating_when_the_radio_changes_units() {
    use purifier_profiles::numeric;
    static DAYS: BoardProfile = BoardProfile {
        protocol: &numeric::RMB1,
        ..MB4
    };
    static LONGER: BoardProfile = BoardProfile {
        filter_lifetime: RMB1.filter_lifetime,
        ..MB4
    };
    for (profile, life, elapsed) in [(&MB4, 50, 1750), (&DAYS, 50, 72), (&LONGER, 74, 1750)] {
        let mut unit = Appliance::with_segments(profile);
        unit.restore_filter(1750 * 3600);
        assert_eq!(unit.read_numeric(4, 1), Ok(Int(life)));
        assert_eq!(unit.read_numeric(4, 3), Ok(Int(elapsed)));
        assert_eq!(unit.filter_checkpoint(1750 * 3600), None);
    }
}

#[test]
fn indexed_factory_counts_days_from_the_polled_products_filter_rating() {
    static DAYS: BoardProfile = BoardProfile {
        protocol: &purifier_profiles::numeric::RMB1,
        ..MB4
    };
    for (hours, elapsed, left) in [(0, 0, 145), (1750, 72, 73), (3500, 145, 0), (6000, 250, 0)] {
        let mut unit = Appliance::with_segments(&DAYS);
        unit.restore_filter(hours * 3600);
        assert_eq!(unit.read_numeric(4, 3), Ok(Int(elapsed)));
        assert_eq!(unit.read_numeric(4, 4), Ok(Int(left)));
        if hours >= 3500 {
            assert_eq!(unit.read_numeric(4, 1), Ok(Int(0)));
        }
    }
    for board in [&MB4, &MB4A] {
        let unit = Appliance::with_segments(board);
        assert_eq!(unit.read_numeric(4, 4), Err(miot_session::code::BAD_VALUE));
    }
}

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
        let mut inputs = Polling::new(false);
        unit.restore_filter(3599);
        for ms in 0..=1200 {
            inputs.drive_hz(&mut unit, ms, (ms / 2) % 2 == 0, true);
        }
        assert_eq!(unit.filter_checkpoint(3599), None);
        unit.contact(true);
        assert_eq!(unit.filter_checkpoint(3599), Some(3600));
        for ms in 1201..=4500 {
            assert_eq!(inputs.drive_hz(&mut unit, ms, false, true), 0);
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
