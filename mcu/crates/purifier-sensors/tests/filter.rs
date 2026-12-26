//! Host tests for the running-time and UID policies used by the 3H.
use purifier_core::{Wear, WearBands};
use purifier_sensors::{
    filter::{Accounting, Decision, Statistics, accept_replacement_or_newer},
    rfid::TagRead,
};

fn tag(id: u8, use_s: Option<u32>) -> TagRead {
    TagRead {
        uid: [id; 7],
        use_s,
        pages: None,
    }
}

#[test]
fn running_seconds_wear_the_filter_and_the_requested_speed_gives_the_volume() {
    let mut counter = Accounting::<300>::from_stored(60, 3500);
    let bands = WearBands::from_thresholds([35, 75, 115, 150, 250]).unwrap();
    let weight = |applied_hz: u32, pm| bands.classify(applied_hz > 0, pm).map(Wear::half_seconds);
    for _ in 0..299 {
        assert_eq!(
            counter.tick(weight(60, Some(105)), Some(105), 97, |_, _| panic!()),
            None
        );
    }
    assert_eq!(counter.stored_use(), 60 + 448);
    // Demand remains positive during a stop. The half second from the 299th tick survives.
    assert_eq!(
        counter.tick(weight(0, Some(250)), Some(250), 97, |_, _| panic!()),
        None
    );
    assert_eq!(counter.stored_use(), 60 + 448);
    let saved = counter.tick(
        weight(60, Some(140)),
        Some(140),
        97,
        |seconds, requested_hz| {
            assert_eq!((seconds, requested_hz), (300, 97));
            28
        },
    );
    assert_eq!(counter.stored_use(), 60 + 450);
    assert_eq!(
        saved,
        Some(Statistics {
            running_s: 300,
            volume: 28,
            aqi: 140
        })
    );
    assert_eq!(counter.tick(Some(5), None, 0, |_, _| panic!()), None);
    assert_eq!(counter.stored_use(), 512);
}

#[test]
fn an_old_tag_never_rewinds_its_own_filter_but_a_new_filter_brings_its_use() {
    for uid in [None, Some([1; 7])] {
        let mut counter = Accounting::<2>::from_stored(120, 4000);
        let same = counter.reconcile(tag(1, Some(30)), uid, accept_replacement_or_newer);
        assert_eq!(
            same,
            Some(Decision {
                tag_s: 30,
                other_filter: false,
                adopted: false
            })
        );
        assert_eq!(counter.write_back(), Some(([1; 7], 120)));
        assert_eq!(
            counter.reconcile(tag(1, Some(150)), Some([1; 7]), |_, _, _| panic!()),
            None
        );
        assert_eq!(counter.write_back(), Some(([1; 7], 120)));
        let replaced =
            counter.reconcile(tag(2, Some(20)), Some([1; 7]), accept_replacement_or_newer);
        assert_eq!(
            replaced,
            Some(Decision {
                tag_s: 20,
                other_filter: true,
                adopted: true
            })
        );
        assert_eq!(counter.write_back(), Some(([2; 7], 20)));
        assert_eq!(
            counter.reconcile(tag(3, None), Some([2; 7]), |_, _, _| panic!()),
            None
        );
        assert_eq!(counter.stored_use(), 20);
        assert_eq!(counter.write_back(), None);
    }
}

#[test]
fn a_reset_restarts_the_saving_period_and_a_new_use_or_lifetime_does_not() {
    let mut counter = Accounting::<2>::from_stored(0, 3500);
    assert!(
        counter
            .reconcile(tag(1, Some(60)), None, accept_replacement_or_newer)
            .unwrap()
            .adopted
    );
    assert_eq!(counter.write_back(), Some(([1; 7], 60)));
    assert_eq!(counter.tick(Some(4), None, 11, |_, _| panic!()), None);
    counter.reset();
    assert_eq!(counter.write_back(), Some(([1; 7], 0)));
    assert_eq!(counter.tick(Some(2), None, 11, |_, _| panic!()), None);
    counter.set_use(1000 * 3600);
    counter.set_max_hours(2000);
    assert_eq!(counter.life().life_pct, 50);
    assert_eq!(
        counter.tick(Some(2), None, 11, |_, _| 0),
        Some(Statistics {
            running_s: 2,
            volume: 0,
            aqi: 0
        })
    );
    assert_eq!(counter.write_back(), Some(([1; 7], 1000 * 3600 + 1)));
}

#[test]
fn an_incomplete_read_does_not_consume_the_replacement() {
    let mut counter = Accounting::<2>::from_stored(120, 4000);
    let known = Some([1; 7]);
    counter.reconcile(tag(1, Some(120)), known, accept_replacement_or_newer);
    for _ in 0..2 {
        assert_eq!(
            counter.reconcile(tag(2, None), known, |_, _, _| panic!()),
            None
        );
        assert_eq!(counter.write_back(), None);
        assert_eq!(counter.stored_use(), 120);
    }
    let decision = counter.reconcile(tag(2, Some(20)), known, accept_replacement_or_newer);
    assert!(decision.is_some_and(|d| d.adopted && d.other_filter));
    assert_eq!(counter.write_back(), Some(([2; 7], 20)));
    assert_eq!(
        counter.reconcile(tag(2, Some(30)), known, |_, _, _| panic!()),
        None
    );
}
