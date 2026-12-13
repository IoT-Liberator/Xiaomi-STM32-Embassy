//! Property tests on synthetic images: losslessness, write isolation, diff correctness, slot table.

use eeprom_3h::fields::{self, FieldInfo};
use eeprom_3h::{Image, Location, PAGE_SIZE, SIZE, SLOT_COUNT, Slot, location};
use proptest::prelude::*;

/// Every slot v17 maps to a place of its own, transcribed from the v17 table independently of `slot.rs`.
/// All other ids below `SLOT_COUNT` are parked at `0x1FE0`.
const PLACED: &[(u8, u16)] = &[
    (0x00, 0x0040),
    (0x01, 0x0044),
    (0x0C, 0x0048),
    (0x0D, 0x004C),
    (0x1C, 0x0050),
    (0x1E, 0x0054),
    (0x21, 0x0060),
    (0x22, 0x0080),
    (0x23, 0x00A0),
    (0x24, 0x00C0),
    (0x25, 0x00E0),
    (0x26, 0x0100),
    (0x27, 0x0120),
    (0x28, 0x0140),
    (0x29, 0x0160),
    (0x2A, 0x0180),
    (0x2B, 0x01A0),
    (0x2C, 0x01C0),
    (0x3F, 0x01E0),
    (0x41, 0x01E4),
    (0x43, 0x01E8),
    (0x44, 0x01EC),
    (0x45, 0x0200),
    (0x46, 0x0204),
    (0x47, 0x0208),
    (0x48, 0x020C),
    (0x49, 0x0210),
    (0x4A, 0x0214),
    (0x4B, 0x0218),
    (0x4C, 0x0220),
    (0x4D, 0x0224),
    (0x4E, 0x0228),
    (0x4F, 0x022C),
    (0x50, 0x0230),
    (0x51, 0x0234),
    (0x52, 0x0238),
    (0x53, 0x01F0),
    (0x54, 0x02A0),
    (0x55, 0x02C0),
    (0x57, 0x0240),
    (0x59, 0x0244),
    (0x5A, 0x0248),
    (0x5B, 0x024C),
    (0x5C, 0x0250),
    (0x5D, 0x0260),
    (0x5E, 0x0264),
    (0x5F, 0x0268),
    (0x60, 0x026C),
    (0x61, 0x0270),
    (0x62, 0x0274),
    (0x63, 0x0280),
    (0x64, 0x0284),
    (0x65, 0x0288),
    (0x66, 0x028C),
    (0x67, 0x0290),
    (0x68, 0x0294),
    (0x69, 0x0298),
    (0x71, 0x01F4),
    (0x73, 0x01F8),
    (0x74, 0x0058),
    (0x75, 0x02A0),
    (0x76, 0x02A4),
    (0x77, 0x02E0),
];

fn image() -> impl Strategy<Value = Image> {
    proptest::collection::vec(any::<u8>(), SIZE)
        .prop_map(|bytes| Image::from_bytes(&bytes).unwrap())
}

fn field() -> impl Strategy<Value = FieldInfo> {
    proptest::sample::select(fields::ALL)
}

#[test]
fn slot_table_matches_v17() {
    for id in 0..=u8::MAX {
        let slot = Slot(id);
        let expected = if usize::from(id) < SLOT_COUNT {
            Some(
                PLACED
                    .iter()
                    .find(|(s, _)| *s == id)
                    .map_or(0x1FE0, |(_, address)| *address),
            )
        } else {
            None
        };
        assert_eq!(
            location(slot).map(Location::address),
            expected,
            "slot {id:#04x}"
        );
        assert_eq!(slot.is_parked(), expected == Some(0x1FE0), "slot {id:#04x}");
    }
    assert_eq!(
        location(Slot(0x1D)).map(Location::address),
        Some(fields::BEEP_STATE.info().address)
    );
}

/// Overwrites `info` in `image` with `fill` through the typed API and returns the result.
fn set_bytes(image: &Image, info: &FieldInfo, fill: &[u8; 16]) -> Image {
    use eeprom_3h::{Marker, Opaque16, RawWord};
    let mut out = image.clone();
    let word = u32::from_le_bytes([fill[0], fill[1], fill[2], fill[3]]);
    // One representative typed setter per width and kind; the per-type codecs are covered by `typed_get_set_is_lossless`.
    match (info.len, info.address) {
        (16, 0x0020) => out.set(fields::MARKER, &Marker::from_raw(*fill)),
        (16, 0x02A0) => out.set(fields::COLA0, &Opaque16::from_raw(*fill)),
        (16, _) => out.set(fields::COLA1, &Opaque16::from_raw(*fill)),
        (_, 0x02A0) => out.set(fields::DATA_RESET, &RawWord::from_raw(word)),
        (_, 0x02A4) => out.set(fields::SUBMODE, &RawWord::from_raw(word)),
        _ => {
            let mut bytes = out.into_bytes();
            bytes[info.range()].copy_from_slice(&fill[..4]);
            out = Image::from_array(bytes);
        }
    }
    out
}

macro_rules! lossless {
    ($image:expr, $($field:expr),+ $(,)?) => {$({
        let mut copy = $image.clone();
        let value = $image.get($field);
        copy.set($field, &value);
        prop_assert_eq!(&copy.as_bytes()[..], &$image.as_bytes()[..], "{}", $field.info().name);
    })+};
}

macro_rules! isolated {
    ($image:expr, $other:expr, $($field:expr),+ $(,)?) => {$({
        // Take the value from another random image, store it here: only the field's bytes may change, and they must match.
        let mut copy = $image.clone();
        copy.set($field, &$other.get($field));
        let range = $field.range();
        prop_assert_eq!(&copy.as_bytes()[range.clone()], &$other.as_bytes()[range.clone()], "{}", $field.info().name);
        prop_assert_eq!(&copy.as_bytes()[..range.start], &$image.as_bytes()[..range.start], "{}", $field.info().name);
        prop_assert_eq!(&copy.as_bytes()[range.end..], &$image.as_bytes()[range.end..], "{}", $field.info().name);
    })+};
}

macro_rules! every_field {
    ($apply:ident $(, $args:expr)*) => {
        $apply!(
            $($args,)*
            fields::MARKER, fields::MODE, fields::USE_TIME, fields::APP_EXTRA, fields::LED_LEVEL, fields::I2C_RECOVERIES,
            fields::RUN_STATE, fields::STORED_VERSION, fields::CHILD_LOCK, fields::COUNTRY, fields::AQI_THRESHOLD_GOOD_H,
            fields::LED_STATE, fields::LEVEL_SPEED[0], fields::LEVEL_SPEED[1], fields::LEVEL_SPEED[2], fields::LEVEL_SPEED[3],
            fields::LEVEL_SPEED[4], fields::LEVEL_SPEED[5], fields::FAVORITE_SPEED, fields::FILTER_USE, fields::PURIFY_VOLUME,
            fields::AQI_SUM, fields::AQI_SAMPLES, fields::FILTER_MAX_TIME, fields::COLA0, fields::COLA1, fields::BEEP_STATE,
            fields::DATA_RESET, fields::SUBMODE,
        )
    };
}

macro_rules! names {
    ($($field:expr),+ $(,)?) => {
        vec![$($field.info().name),+]
    };
}

#[test]
fn every_field_macro_lists_the_whole_catalogue() {
    // Keeps the list above honest: same fields, same order, no duplicates, as `fields::ALL`.
    let listed: Vec<&str> = every_field!(names);
    let catalogue: Vec<&str> = fields::ALL.iter().map(|f| f.name).collect();
    assert_eq!(listed, catalogue);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn bytes_round_trip(bytes in proptest::collection::vec(any::<u8>(), SIZE)) {
        let image = Image::from_bytes(&bytes).unwrap();
        prop_assert_eq!(&image.as_bytes()[..], &bytes[..]);
        prop_assert_eq!(&image.into_bytes()[..], &bytes[..]);
    }

    #[test]
    fn typed_get_set_is_lossless(image in image()) {
        every_field!(lossless, image);
    }

    #[test]
    fn typed_set_touches_only_its_field(image in image(), other in image()) {
        every_field!(isolated, image, other);
    }

    #[test]
    fn write_of_read_is_the_identity(image in image()) {
        let mut copy = image.clone();
        copy.write(&image.read());
        prop_assert_eq!(&copy.as_bytes()[..], &image.as_bytes()[..]);
    }

    #[test]
    fn write_touches_only_record_owned_bytes(image in image(), other in image()) {
        let mut copy = image.clone();
        copy.write(&other.read());
        let owned = |i: usize| fields::ALL.iter().any(|f| f.record_owned && f.range().contains(&i));
        for i in 0..SIZE {
            let expected = if owned(i) { other.as_bytes()[i] } else { image.as_bytes()[i] };
            prop_assert_eq!(copy.as_bytes()[i], expected, "offset {:#06x}", i);
        }
        prop_assert_eq!(copy.read(), other.read());
    }

    #[test]
    fn diff_is_page_bounded_and_sufficient(image in image(), info in field(), fill in any::<[u8; 16]>()) {
        let target = set_bytes(&image, &info, &fill);
        let mut bytes = *image.as_bytes();
        let mut written = 0;
        for write in image.diff(&target) {
            let start = usize::from(write.address);
            prop_assert!(!write.data.is_empty() && write.data.len() <= PAGE_SIZE);
            prop_assert_eq!(start / PAGE_SIZE, (start + write.data.len() - 1) / PAGE_SIZE, "write crosses a page");
            prop_assert!(info.range().start <= start && start + write.data.len() <= info.range().end, "write outside the changed field");
            bytes[start..start + write.data.len()].copy_from_slice(write.data);
            written += 1;
        }
        prop_assert_eq!(&bytes[..], &target.as_bytes()[..]);
        prop_assert!(written <= 1, "a field inside one page needs at most one write");
        prop_assert_eq!(target.diff(&target).count(), 0);
    }

    #[test]
    fn diff_between_unrelated_images_is_sufficient(a in image(), b in image()) {
        let mut bytes = *a.as_bytes();
        for write in a.diff(&b) {
            let start = usize::from(write.address);
            prop_assert_eq!(start / PAGE_SIZE, (start + write.data.len() - 1) / PAGE_SIZE);
            bytes[start..start + write.data.len()].copy_from_slice(write.data);
        }
        prop_assert_eq!(&bytes[..], &b.as_bytes()[..]);
    }
}
