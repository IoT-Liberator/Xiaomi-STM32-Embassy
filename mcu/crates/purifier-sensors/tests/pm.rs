//! Synthetic UART streams through the application receiver.
use core::num::NonZeroU32;
use drv_pms::{Kind, Reading, encode};
use embassy_futures::block_on;
use purifier_core::{Instant, Pm25Tracker};
use purifier_sensors::pm::{CoarseIndex, Receiver};

#[test]
fn a_frame_is_stamped_when_its_last_byte_comes() {
    let a = encode(Reading::new(Kind::H42, 75));
    let b = encode(Reading::new(Kind::H43, 50));
    let mut rx = Receiver::new();
    let mut prefix = &a[..4];
    assert_eq!(block_on(rx.receive(&mut prefix, || panic!())), Ok(None));
    let data = [&a[4..], &b].concat();
    let mut wire = data.as_slice();
    let first = block_on(rx.receive(&mut wire, || 33)).unwrap().unwrap();
    assert!(first.first && !first.identify);
    let second = block_on(rx.receive(&mut wire, || 40)).unwrap().unwrap();
    assert!(!second.first && !second.identify);
    assert_eq!(second.raw.pm25(), 50);
    let mut ages = Pm25Tracker::new(NonZeroU32::new(10).unwrap());
    ages.update(Instant::from_millis(first.at_ms), first.raw.reported_pm25());
    assert_eq!(ages.current(Instant::from_millis(42)), Some(47));
    assert_eq!(ages.current(Instant::from_millis(43)), None);
}

#[test]
fn only_the_first_valid_frame_of_an_h43_sensor_asks_for_its_identity() {
    let good = encode(Reading::new(Kind::H43, 55));
    let mut bad = good;
    bad[31] ^= 1;
    let mut rx = Receiver::new();
    assert_eq!(
        block_on(rx.receive(&mut bad.as_slice(), || panic!())),
        Ok(None)
    );
    for (at, identify) in [(1, true), (3, false)] {
        let sample = block_on(rx.receive(&mut good.as_slice(), || at))
            .unwrap()
            .unwrap();
        assert_eq!(sample.identify, identify);
    }
}

#[test]
fn the_coarse_index_is_limited_to_1_through_100() {
    assert_eq!(CoarseIndex::from_raw(0).get(), 1);
    assert_eq!(CoarseIndex::from_raw(101).get(), 100);
}

#[test]
fn another_kind_counts_after_three_frames_in_a_row() {
    use Kind::{H42, H43, H44};
    let run = |kinds: &[Kind]| -> Vec<(bool, bool)> {
        let mut rx = Receiver::new();
        kinds
            .iter()
            .map(|&k| {
                let frame = encode(Reading::new(k, 20));
                let s = block_on(rx.receive(&mut frame.as_slice(), || 1))
                    .unwrap()
                    .unwrap();
                (s.changed, s.identify)
            })
            .collect()
    };
    const NO: (bool, bool) = (false, false);
    // From H43 to H44 and back: identified at the start and after the return.
    assert_eq!(
        run(&[H43, H43, H44, H44, H44, H44, H43, H43, H43, H43]),
        [
            (false, true),
            NO,
            NO,
            NO,
            (true, false),
            NO,
            NO,
            NO,
            (true, true),
            NO
        ]
    );
    // Odd frames, in between or of different kinds, change nothing.
    assert!(
        run(&[H44, H43, H43, H44, H43, H43, H42, H43, H44])
            .iter()
            .all(|r| *r == NO)
    );
    // A wrong first frame does not stick.
    assert_eq!(run(&[H42, H43, H43, H43])[3], (true, true));
}

#[test]
fn only_h44_has_an_index_and_its_status_selects_the_layout() {
    for (kind, status, upper, expected) in [
        (Kind::H42, 0, 80, None),
        (Kind::H43, 1, 80, None),
        (Kind::H44, 0, 80, Some(8)),
        (Kind::H44, 2, 80, Some(8)),
        (Kind::H44, 1, 80, Some(39)),
        (Kind::H44, 0xf1, 81, Some(39)),
        (Kind::H44, 1, 19, Some(1)),
        (Kind::H44, 1, u16::MAX, Some(100)),
    ] {
        let mut words = [0; 13];
        words[1] = 20;
        words[2] = upper;
        words[3] = 8;
        words[12] = status;
        let frame = Reading::from_words(kind, words);
        assert_eq!(
            CoarseIndex::from_frame(&frame).map(CoarseIndex::get),
            expected
        );
    }
}
