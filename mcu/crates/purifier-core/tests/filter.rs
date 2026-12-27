//! Filter accounting checks.
use proptest::prelude::*;
use purifier_core::{FilterAccount, Wear, WearBands};

#[test]
fn pm25_puts_the_air_in_one_of_three_wear_bands() {
    assert!(WearBands::from_thresholds([35, 0, 115, 150, 250]).is_none());
    assert!(WearBands::from_thresholds([35, 160, 115, 150, 250]).is_none());
    let bands = WearBands::from_thresholds([35, 75, 115, 150, 250]).unwrap();
    assert_eq!(bands.classify(false, Some(500)), None, "stopped");
    for (pm, expected) in [
        (None, Wear::Light),
        (Some(0), Wear::Light),
        (Some(35), Wear::Light),
        (Some(75), Wear::Light),
        (Some(76), Wear::Medium),
        (Some(115), Wear::Medium),
        (Some(150), Wear::Medium),
        (Some(151), Wear::Heavy),
        (Some(250), Wear::Heavy),
        (Some(999), Wear::Heavy),
    ] {
        assert_eq!(bands.classify(true, pm), Some(expected), "{pm:?}");
    }
    // The EEPROM-backed "good" threshold moves the light/medium edge.
    let moved = WearBands::from_thresholds([35, 100, 115, 150, 250]).unwrap();
    assert_eq!(moved.classify(true, Some(100)), Some(Wear::Light));
    assert_eq!(moved.classify(true, Some(101)), Some(Wear::Medium));
}

#[test]
fn a_lifetime_outside_2000_to_6000_hours_becomes_3500_and_use_saturates() {
    for (hours, pct) in [(0, 100), (100, 97), (3500, 0), (4000, 0)] {
        assert_eq!(
            FilterAccount::from_stored(hours * 3600, 3500)
                .life()
                .life_pct,
            pct
        );
    }
    for max in [0, 1999, 6001, u32::MAX] {
        assert_eq!(FilterAccount::from_stored(0, max).max_hours(), 3500);
    }
    for max in [2000, 6000] {
        assert_eq!(
            u32::from(FilterAccount::from_stored(0, max).max_hours()),
            max
        );
    }
    let mut saturated = FilterAccount::from_stored(u32::MAX, 3500);
    for _ in 0..10000 {
        saturated.second(Wear::Heavy);
    }
    assert_eq!(saturated.stored_use(), u32::MAX / 2);
    assert_eq!(saturated.life().used_hours, u16::MAX);
}
proptest! {
    #[test]
    fn wear_adds_up_and_life_never_rises(
        s in 0u32..1_000_000,
        a in 0u16..100,
        b in 0u16..100,
        c in 0u16..100,
    ) {
        let mut account = FilterAccount::from_stored(s, 3500);
        let mut previous = account.life().life_pct;
        for (n, wear) in [(a, Wear::Light), (b, Wear::Medium), (c, Wear::Heavy)] {
            for _ in 0..n {
                account.second(wear);
                let life = account.life().life_pct;
                prop_assert!(life <= previous && life <= 100);
                previous = life;
            }
        }
        prop_assert_eq!(account.stored_use(), s + u32::from(a) + 3 * u32::from(b) / 2 + 2 * u32::from(c));
    }
}

fn reference_life(stored: u32, max: u32) -> (u8, u16) {
    let max = if (2000..=6000).contains(&max) {
        u64::from(max)
    } else {
        3500
    };
    let seconds = u64::from(stored).min(u64::from(u32::MAX) / 2);
    let hours = seconds / 3600;
    let used_hours = u16::try_from(hours.min(u64::from(u16::MAX))).unwrap();
    let life_pct = if hours >= max {
        0
    } else {
        u8::try_from((max - hours) * 100 / max).unwrap()
    };
    (life_pct, used_hours)
}

#[test]
fn an_hour_is_full_at_3600_weighted_seconds() {
    let before = FilterAccount::from_stored(3599, 3500).life();
    assert_eq!((before.used_hours, before.life_pct), (0, 100));
    let at = FilterAccount::from_stored(3600, 3500).life();
    assert_eq!((at.used_hours, at.life_pct), (1, 99));

    for (wear, seed, first_seconds) in [
        (Wear::Light, 3598, 3599),
        (Wear::Medium, 3597, 3598),
        (Wear::Heavy, 3596, 3598),
    ] {
        let mut account = FilterAccount::from_stored(seed, 3500);
        account.second(wear);
        assert_eq!(account.stored_use(), first_seconds);
        assert_eq!(account.life().used_hours, 0);
        account.second(wear);
        assert_eq!(account.stored_use(), 3600);
        assert_eq!(
            (account.life().used_hours, account.life().life_pct),
            (1, 99)
        );
    }
}

#[test]
fn life_and_hours_match_the_reference_at_every_hour() {
    for max in [2000, 2001, 3500, 5999, 6000] {
        for hours in 0..=6100 {
            for offset in [0, 1, 3599] {
                let seconds = hours * 3600 + offset;
                let life = FilterAccount::from_stored(seconds, max).life();
                assert_eq!(
                    (life.life_pct, life.used_hours),
                    reference_life(seconds, max),
                    "seconds={seconds}, max={max}"
                );
            }
        }
    }
}

proptest! {
    #[test]
    fn life_and_hours_match_the_reference_for_any_stored_value(stored: u32, max: u32) {
        let life = FilterAccount::from_stored(stored, max).life();
        prop_assert_eq!((life.life_pct, life.used_hours), reference_life(stored, max));
    }
}
