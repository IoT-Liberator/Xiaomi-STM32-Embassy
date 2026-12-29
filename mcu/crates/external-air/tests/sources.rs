//! Source protocol rules independent of UART parsing and motor calibration.
use external_air::{
    CAPACITY,
    Channel::*,
    Error, MAX_MS, Observation, Show, Sources, State,
    Value::{self, *},
    Winner,
};

fn report(id: u16, seq: u16, remaining_ms: u32, values: [Option<Value>; 6]) -> Observation {
    Observation {
        id,
        seq,
        age_ms: 10,
        remaining_ms,
        values,
    }
}

fn pair(id: u16, seq: u16, pm25: i32, pm10: i32, ttl: u32) -> Observation {
    report(
        id,
        seq,
        ttl,
        [Some(Valid(pm25)), None, Some(Valid(pm10)), None, None, None],
    )
}

fn fine(id: u16, seq: u16, pm25: i32, ttl: u32) -> Observation {
    report(
        id,
        seq,
        ttl,
        [Some(Valid(pm25)), None, None, None, None, None],
    )
}

fn sources() -> Sources {
    let mut s = Sources::new();
    s.set_enabled(true);
    s.register(1, "ALPSTUGA", 0x31).unwrap();
    s.register(2, "4 Pro", 0x3f).unwrap();
    s.local(Pm25, Some(12), 0, 5000);
    s
}

#[test]
fn paired_mass_precedes_maximum_and_each_expiration_order_is_independent() {
    for (fine_ttl, pair_ttl) in [(3000, 1000), (1000, 3000)] {
        let mut s = sources();
        s.observe(0, fine(1, 1, 34, fine_ttl)).unwrap();
        s.observe(0, pair(2, 1, 20, 80, pair_ttl)).unwrap();
        assert_eq!(s.deadline(0), 1000);
        assert_eq!(s.effective(Pm25, 999), Some(Winner { id: 1, value: 34 }));
        assert_eq!(s.effective(Coarse, 999), Some(Winner { id: 2, value: 39 }));
        assert_eq!(s.reading(1, Pm10, 999).state, State::Missing);
        assert_eq!(s.reading(1, Coarse, 999).state, State::Missing);
        assert_eq!(s.deadline(1000), 3000);
        if fine_ttl < pair_ttl {
            assert_eq!(s.effective(Pm25, 1000), Some(Winner { id: 2, value: 20 }));
            assert_eq!(s.effective(Coarse, 1000), Some(Winner { id: 2, value: 39 }));
        } else {
            assert_eq!(s.effective(Pm25, 1000), Some(Winner { id: 1, value: 34 }));
            assert_eq!(s.effective(Coarse, 1000), None);
        }
        assert_eq!(s.effective(Pm25, 3000), Some(Winner { id: 0, value: 12 }));
        assert_eq!(s.effective(Coarse, 3000), None);
        assert_eq!(s.reading(2, Coarse, 3000).state, State::Expired);
        assert_eq!(s.effective(Pm25, 5000), None);
        assert_eq!(s.deadline(5000), u64::MAX);
    }
}

#[test]
fn partial_observations_recompute_only_with_the_same_live_producer() {
    let mut s = sources();
    s.observe(0, pair(2, 5, 20, 80, 2000)).unwrap();
    let mut update = report(2, 6, 3000, [None, None, None, Some(Valid(123)), None, None]);
    s.observe(100, update).unwrap();
    assert_eq!(s.effective(Coarse, 1999).unwrap().value, 39);
    s.observe(300, fine(2, 6, 29, 1000)).unwrap();
    assert_eq!(s.effective(Coarse, 300).unwrap().value, 33);
    assert_eq!(s.effective(Pm10, 300).unwrap().value, 80);
    update.values = [None, None, Some(Valid(200)), None, None, None];
    s.observe(300, update).unwrap();
    assert_eq!(s.effective(Coarse, 300).unwrap().value, 100);
    assert_eq!(s.effective(Tvoc, 300).unwrap().value, 123);
    s.observe(305, pair(2, 7, 30, 30, 100)).unwrap();
    assert_eq!(s.effective(Coarse, 305).unwrap().value, 1);
    s.observe(306, pair(2, 8, 2, 65535, 100)).unwrap();
    assert_eq!(s.effective(Coarse, 306).unwrap().value, 100);
    assert_eq!(s.effective(Coarse, 406), None);
    assert_eq!(s.effective(Tvoc, 406).unwrap().value, 123);
}

#[test]
fn metadata_duplicate_and_ambiguous_sequence_do_not_move_the_deadline() {
    let mut s = sources();
    let q = fine(1, 65535, 34, 40);
    s.observe(1, q).unwrap();
    s.register(1, "Cameră", 0x31).unwrap();
    assert_eq!(s.name(1), Some("Cameră"));
    assert_eq!(
        s.observe(
            40,
            Observation {
                remaining_ms: MAX_MS,
                ..q
            }
        ),
        Err(Error::Duplicate)
    );
    assert_eq!(s.observe(40, fine(1, 65535, 35, 500)), Err(Error::Stale));
    assert_eq!(s.observe(40, fine(1, 65534, 35, 500)), Err(Error::Stale));
    assert_eq!(s.observe(40, fine(1, 32767, 36, 500)), Err(Error::Stale));
    assert_eq!(s.reading(1, Pm25, 40).age_ms, 49);
    assert_eq!(s.reading(1, Pm25, 40).remaining_ms, 1);
    assert_eq!(s.reading(1, Pm25, 41).state, State::Expired);
    assert_eq!(s.observe(41, q), Err(Error::Duplicate));
    s.observe(42, fine(1, 0, 34, 40)).unwrap();
    assert_eq!(s.reading(1, Pm25, 42).age_ms, 10);
    assert_eq!(s.effective(Pm25, 42).unwrap().id, 1);
    s.observe(43, fine(1, 32767, 0, 40)).unwrap();
    assert_eq!(s.reading(1, Pm25, 43).valid(), Some(0));
    assert_eq!(s.reading(1, Pm25, u64::MAX).age_ms, u32::MAX);
}

#[test]
fn preserve_zero_null_invalid_missing_and_expired_as_distinct_states() {
    let mut s = sources();
    s.observe(
        0,
        report(
            2,
            0,
            10,
            [
                Some(Valid(0)),
                Some(Null),
                Some(Invalid),
                None,
                Some(Valid(-123)),
                Some(Valid(1000)),
            ],
        ),
    )
    .unwrap();
    assert_eq!(s.reading(2, Pm25, 1).valid(), Some(0));
    assert_eq!(s.reading(2, Pm1, 1).state, State::Null);
    assert_eq!(s.reading(2, Pm10, 1).state, State::Invalid);
    assert_eq!(s.reading(2, Tvoc, 1).state, State::Missing);
    assert_eq!(s.reading(2, Temperature, 1).valid(), Some(-123));
    assert_eq!(s.reading(2, Humidity, 1).valid(), Some(1000));
    assert_eq!(s.effective(Temperature, 1), None);
    assert_eq!(s.effective(Humidity, 1), None);
    assert_eq!(s.reading(2, Pm25, 10).state, State::Expired);
    assert_eq!(s.reading(2, Pm25, 10).valid(), None);
    assert_eq!(s.reading(2, Tvoc, 10).state, State::Missing);
    assert_eq!(s.effective(Coarse, 1), None);
}

#[test]
fn rejection_is_atomic_even_when_only_the_last_field_is_bad() {
    let mut s = sources();
    assert_eq!(s.observe(0, pair(1, 0, 20, 80, 100)), Err(Error::Channel));
    assert_eq!(s.observe(0, fine(0, 0, 20, 100)), Err(Error::Id));
    assert_eq!(s.observe(0, fine(3, 0, 20, 100)), Err(Error::Id));
    assert_eq!(
        s.observe(0, report(1, 0, 100, [None; 6])),
        Err(Error::Channel)
    );
    assert_eq!(s.observe(0, fine(1, 0, 20, 0)), Err(Error::Range));
    assert_eq!(s.observe(0, fine(1, 0, 20, MAX_MS + 1)), Err(Error::Range));
    let old = Observation {
        age_ms: MAX_MS + 1,
        ..fine(1, 0, 20, 100)
    };
    assert_eq!(s.observe(0, old), Err(Error::Range));
    s.observe(
        1,
        Observation {
            age_ms: MAX_MS,
            ..fine(1, 0, 20, MAX_MS)
        },
    )
    .unwrap();
    let mut bad = pair(2, 1, 55, 80, 100);
    for (channel, value) in [
        (Pm25, -1),
        (Pm1, 65536),
        (Pm10, 65536),
        (Tvoc, -1),
        (Temperature, -32769),
        (Humidity, 1001),
    ] {
        let mut candidate = bad;
        candidate.values[channel as usize] = Some(Valid(value));
        assert_eq!(s.observe(1, candidate), Err(Error::Range));
        assert_eq!(s.reading(2, Pm25, 1).state, State::Missing);
    }
    bad.values[Pm25 as usize] = None;
    s.observe(1, bad).unwrap();
    assert_eq!(s.observe(2, pair(2, 1, 55, 80, 200)), Err(Error::Stale));
    assert_eq!(s.reading(2, Pm25, 2).state, State::Missing);
    assert_eq!(s.reading(2, Pm10, 2).remaining_ms, 99);
}

#[test]
fn binding_revocation_slot_reuse_and_new_sessions_discard_all_old_state() {
    let mut s = sources();
    let generation = s.generation(2);
    s.observe(0, pair(2, 0, 20, 80, 200)).unwrap();
    s.register(2, "ALPSTUGA", 1).unwrap();
    assert_eq!(s.generation(2), generation);
    assert_eq!(s.reading(2, Pm10, 1).state, State::Missing);
    assert_eq!(s.reading(2, Pm25, 1).valid(), Some(20));
    assert_eq!(s.effective(Coarse, 1), None);
    s.pending_show = Some(Show::One(2));
    assert!(s.remove(2));
    assert!(!s.remove(0));
    assert!(!s.remove(2));
    assert_eq!(s.pending_show, Some(Show::Cancel));
    assert_eq!(s.slot(1), None);
    s.register(2, "", 5).unwrap();
    assert_ne!(s.generation(2), generation);
    assert_eq!(s.name(2), Some(""));
    assert_eq!(s.reading(2, Pm25, 2).state, State::Missing);
    s.observe(2, pair(2, 0, 30, 50, 100)).unwrap();
    s.clear_external();
    assert!(!s.enabled());
    assert_eq!(s.name(2), None);
    assert_eq!(s.effective(Pm25, 3).unwrap().value, 12);
    s.reset();
    assert_eq!(s.effective(Pm25, 3), None);
}

#[test]
fn capacity_names_order_and_winner_ties() {
    let mut s = Sources::new();
    assert_eq!(s.register(0, "x", 1), Err(Error::Id));
    assert_eq!(s.register(1, "x", 0), Err(Error::Channel));
    assert_eq!(s.register(1, "x", 64), Err(Error::Channel));
    assert_eq!(s.register(1, "bad\rname", 1), Err(Error::Name));
    assert_eq!(s.register(1, &"a".repeat(25), 1), Err(Error::Name));
    let label = "ă".repeat(12);
    for i in 1..=CAPACITY {
        s.register(i as u16, &label, 1).unwrap();
        assert_eq!(s.slot(i - 1), Some(i as u16));
        assert_eq!(s.name(i as u16), Some(label.as_str()));
    }
    assert_eq!(s.register(9, "9", 1), Err(Error::Capacity));
    assert_eq!(s.slot(8), None);
    s.observe(0, fine(2, 1, 17, 100)).unwrap();
    assert_eq!(s.effective(Pm25, 1), None);
    s.set_enabled(true);
    s.observe(1, fine(2, 2, 17, 100)).unwrap();
    s.observe(2, fine(1, 2, 17, 100)).unwrap();
    assert_eq!(s.effective(Pm25, 2).unwrap().id, 2);
    s.local(Pm25, Some(17), 3, 200);
    assert_eq!(s.effective(Pm25, 3).unwrap().id, 2);
    assert_eq!(s.effective(Pm25, 101).unwrap().id, 0);
    s.set_enabled(false);
    assert_eq!(s.effective(Pm25, 102).unwrap().id, 0);
}

#[test]
fn eight_sources_fit_the_controller_budget() {
    let bytes = core::mem::size_of::<Sources>();
    println!("Eight producers and local state: {bytes} static bytes");
    assert!(bytes <= 2048);
}

#[test]
fn temporarily_withdrawn_channels_keep_their_sequence_until_source_removal() {
    let mut s = sources();
    s.observe(1, pair(2, u16::MAX, 20, 80, 1000)).unwrap();
    s.register(2, "4 Pro", Pm25.mask()).unwrap();
    s.register(2, "4 Pro", Pm25.mask() | Pm10.mask()).unwrap();
    let total = |seq| {
        report(
            2,
            seq,
            2000,
            [None, None, Some(Valid(80)), None, None, None],
        )
    };
    for stale in [u16::MAX, u16::MAX - 1, 32767] {
        assert_eq!(s.observe(2, total(stale)), Err(Error::Stale));
        assert_eq!(s.reading(2, Pm10, 2).state, State::Missing);
        assert_eq!(s.effective(Coarse, 2), None);
    }
    assert_eq!(s.reading(2, Pm25, 2).remaining_ms, 999);
    s.observe(3, total(0)).unwrap();
    assert_eq!(s.reading(2, Pm10, 3).valid(), Some(80));
    assert_eq!(s.effective(Coarse, 3).unwrap().value, 39);
    s.observe(4, pair(2, 1, 20, 80, 2000)).unwrap();
    assert_eq!(s.effective(Coarse, 4), Some(Winner { id: 2, value: 39 }));
}

#[test]
fn staggered_matter_reports_overlap_until_either_deadline_without_renewal() {
    for reverse in [false, true] {
        let mut s = sources();
        let fine = fine(2, 1, 20, 66_000);
        let total = report(
            2,
            9,
            66_000,
            [None, None, Some(Valid(80)), None, None, None],
        );
        let (first, second) = if reverse {
            (total, fine)
        } else {
            (fine, total)
        };
        s.observe(0, first).unwrap();
        assert_eq!(s.effective(Coarse, 0), None);
        s.observe(5000, second).unwrap();
        let index = s.reading(2, Coarse, 5000);
        assert_eq!(index.valid(), Some(39));
        assert_eq!((index.age_ms, index.remaining_ms), (5010, 61_000));
        assert_eq!(s.observe(60_000, first), Err(Error::Duplicate));
        assert_eq!(s.reading(2, Coarse, 65_999).valid(), Some(39));
        assert_eq!(s.reading(2, Coarse, 66_000).state, State::Expired);
        assert_eq!(s.effective(Coarse, 66_000), None);
    }
}

#[test]
fn refreshed_fine_channel_never_renews_total_and_invalidations_are_immediate() {
    let mut s = sources();
    s.observe(0, fine(2, 1, 20, 66_000)).unwrap();
    s.observe(
        5000,
        report(
            2,
            1,
            66_000,
            [None, None, Some(Valid(80)), None, None, None],
        ),
    )
    .unwrap();
    s.observe(30_000, fine(2, 2, 30, 66_000)).unwrap();
    assert_eq!(s.reading(2, Coarse, 30_000).valid(), Some(32));
    assert_eq!(s.reading(2, Coarse, 71_000).valid(), None);
    for (seq, v) in [(2, Null), (3, Invalid)] {
        s.observe(
            71_001,
            report(2, seq, 2000, [None, None, Some(v), None, None, None]),
        )
        .unwrap();
        assert_eq!(s.effective(Coarse, 71_001), None);
    }
    assert_eq!(s.reading(2, Pm25, 71_002).valid(), Some(30));
}
