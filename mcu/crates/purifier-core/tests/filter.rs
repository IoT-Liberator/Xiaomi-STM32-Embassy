//! Filter accounting checks.
use proptest::prelude::*;
use purifier_core::{FilterAccount, Wear, filter::Lifetime, profile::AirSample};

#[test]
fn pm25_puts_the_air_in_one_of_three_wear_bands() {
    for (pm25, coarse, expected) in [
        (None, None, Wear::Light),
        (Some(0), None, Wear::Light),
        (Some(55), None, Wear::Light),
        (Some(56), None, Wear::Medium),
        (Some(150), None, Wear::Medium),
        (Some(151), None, Wear::Heavy),
        (Some(u16::MAX), None, Wear::Heavy),
        (Some(0), Some(24), Wear::Light),
        (Some(0), Some(25), Wear::Medium),
        (Some(0), Some(41), Wear::Medium),
        (Some(0), Some(42), Wear::Heavy),
        (None, Some(101), Wear::Light),
    ] {
        let band = AirSample { pm25, coarse }.band();
        assert_eq!(Wear::from_band(false, band), None);
        assert_eq!(Wear::from_band(true, band), Some(expected));
    }
}

#[test]
fn v17_defaults_invalid_lifetimes_to_3500_hours_and_use_saturates() {
    for (hours, pct) in [(0, 100), (100, 97), (3500, 0), (4000, 0)] {
        assert_eq!(
            FilterAccount::from_stored(hours * 3600, 3500)
                .life()
                .life_pct,
            pct
        );
    }
    for max in [0, 1999, 6001, 7000, 8200, u32::MAX] {
        assert_eq!(FilterAccount::from_stored(0, max).max_hours(), 3500);
    }
    for max in [2000, 6000] {
        assert_eq!(
            u32::from(FilterAccount::from_stored(0, max).max_hours()),
            max
        );
    }
    for seed in [u32::MAX / 2 + 1, u32::MAX - 2, u32::MAX - 1] {
        assert_eq!(FilterAccount::from_stored(seed, 3500).stored_use(), seed);
    }
    let mut saturated = FilterAccount::from_stored(u32::MAX - 2, 3500);
    for _ in 0..10000 {
        saturated.second(Wear::Heavy);
    }
    assert_eq!(saturated.stored_use(), u32::MAX - 1);
    assert_eq!(saturated.life().used_hours, u16::MAX);
}

#[test]
fn rounding_changes_only_the_percentage_at_each_hour_of_a_profile() {
    for hours in [3500u16, 7000, 8200] {
        let mut floor_left = FilterAccount::new(0, Lifetime::floor_remaining(hours));
        let mut floor_used = FilterAccount::new(0, Lifetime::floor_used(hours));
        let rated = u32::from(hours);
        for used in 0..=rated + 1 {
            // Both reports use only full hours, even one second before the next.
            let seconds = used * 3600 + 3599;
            floor_left.set_use(seconds);
            floor_used.set_use(seconds);
            let remaining = rated.saturating_sub(used);
            for (account, percent) in [
                (&floor_left, remaining * 100 / rated),
                (&floor_used, (remaining * 100).div_ceil(rated)),
            ] {
                assert_eq!(account.max_hours(), hours);
                assert_eq!(u32::from(account.life().used_hours), used);
                assert_eq!(u32::from(account.days_left()), remaining / 24);
                assert_eq!(u32::from(account.life().life_pct), percent);
            }
        }
    }
}

#[test]
fn exhausted_accounts_keep_the_reported_hours_without_wrapping() {
    for hours in [0, 8200, u16::MAX] {
        for lifetime in [
            Lifetime::floor_remaining(hours),
            Lifetime::floor_used(hours),
        ] {
            let account = FilterAccount::new(u32::MAX - 1, lifetime);
            assert_eq!(account.life().used_hours, u16::MAX);
            assert_eq!(account.life().life_pct, 0);
            assert_eq!(account.days_left(), 0);
        }
    }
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
    let seconds = u64::from(stored.min(u32::MAX - 1));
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

#[test]
fn charge_uses_the_local_band_only_at_a_full_second_of_applied_drive() {
    let mut clock = purifier_core::filter::WearClock::new();
    let start = u64::from(u32::MAX) - 500;
    let early = || panic!("sampled the filter before a full running second");
    assert_eq!(clock.charge(start, true, early), None);
    assert_eq!(clock.charge(start + 999, true, early), None);
    assert_eq!(
        clock.charge(start + 1000, true, || Some(4)),
        Some(Wear::Medium)
    );
    assert_eq!(clock.charge(start + 1999, false, early), None);
    assert_eq!(clock.charge(start + 2000, true, early), None);
    assert_eq!(clock.charge(start + 2999, true, early), None);
    assert_eq!(clock.charge(start + 3000, true, || None), Some(Wear::Light));
    assert_eq!(
        clock.charge(start + 4000, true, || Some(5)),
        Some(Wear::Heavy)
    );
}

#[test]
fn a_stale_sample_cannot_multiply_wear_at_a_second_boundary() {
    // The sample behind the last boundary can also be from the previous
    // low word of the clock. Only the three complete seconds count.
    for boundary in [1_000u64, 1 << 32, (1 << 32) + 1_000] {
        let mut clock = purifier_core::filter::WearClock::new();
        let mut count = 0;
        for now in [boundary - 1000, boundary, boundary - 1]
            .into_iter()
            .chain(boundary..=boundary + 2_000)
        {
            if clock.charge(now, true, || Some(3)).is_some() {
                count += 1;
            }
        }
        assert_eq!(count, 3, "boundary {boundary}");
    }
}
