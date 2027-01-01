//! Reads and writes of single fields leave every other byte as it was.
use purifier_profiles::Model;
use purifier_storage::{Codec, layout::*};

#[test]
fn sparse_products_have_no_image_layout() {
    for model in [Model::Mb4, Model::Mb4a, Model::Rmb1] {
        assert_eq!(Layout::for_model(model), None);
    }
}

fn patterned() -> [u8; 0x300] {
    core::array::from_fn(|i| i as u8)
}

#[test]
fn elite_settings_side_by_side_change_alone() {
    let map = Layout::for_model(Model::Meb1).unwrap();
    let mut image = patterned();
    let mut expected = image;
    assert_eq!(map.bytes(&image, 14), Some(&image[0x120..0x134]));
    for (slot, offset, value) in [
        (0, 0, 1),
        (1, 1, 3),
        (2, 2, 7),
        (3, 3, 2),
        (4, 0x40, 1),
        (9, 0x81, 1),
        (11, 0x80, 0),
    ] {
        assert!(map.write(&mut image, slot, value));
        assert_eq!(map.read(&image, slot), Some(value));
        expected[offset] = value as u8;
        assert_eq!(image, expected);
    }
    assert_eq!(map.read(&image, 5), Some(0x20));
    assert!(!map.write(&mut image, 14, 0));
    assert!(!map.write(&mut image, 2, 0x100));
    assert!(!map.write(&mut image[..10], 2, 0));
    assert_eq!(image, expected);
}

#[test]
fn elite_and_smartmi_reject_foreign_markers_even_in_a_short_prefix() {
    for model in [Model::Meb1.expect_buffered(), Model::Za1.expect_buffered()] {
        let map = Layout::for_model(model.model()).unwrap();
        let mut bytes = patterned();
        let image = &mut bytes[..map.prefix_len()];
        assert!(map.matches(image));
        for marker in [*b"smartmi_air_ma4\0", *b"smartmi_air_va2\0"] {
            image[0x20..0x30].copy_from_slice(&marker);
            assert!(!map.matches(image));
            assert!(!map.write(image, 0, 1));
        }
    }
}

#[test]
fn the_4_and_4_pro_need_their_marker_and_keep_unknown_bytes() {
    for model in [Model::Mb5.expect_buffered(), Model::Vb4.expect_buffered()] {
        let map = Layout::for_model(model.model()).unwrap();
        let mut image = patterned();
        for marker in [*b"smartmi_air_ma4\0", *b"smartmi_air_va2X"] {
            image[0x20..0x30].copy_from_slice(&marker);
            assert!(!map.recognises(&image));
            assert!(!map.write(&mut image, 0, 1));
            assert_eq!(map.read(&image, 0), None);
        }
        image[0x20..0x30].copy_from_slice(&FOUR_MARKER);
        assert!(map.recognises(&image));
        let mut expected = image;
        for (slot, &offset) in FOUR_ADDRESSES.iter().enumerate() {
            if let Some(field) = map.field(slot) {
                assert_eq!(field.address, offset);
                assert_ne!(offset, 0x1fe0);
                assert_eq!(
                    map.bytes(&image, slot).unwrap().len(),
                    usize::from(field.width)
                );
            } else {
                assert!(!map.write(&mut image, slot, 0));
            }
        }
        assert_eq!(map.bytes(&image, 37), Some(&image[0xe0..0xf4]));
        assert!(map.write(&mut image, 0, 6));
        expected[0x40] = 6;
        assert!(map.write(&mut image, 15, 1450));
        expected[0x74..0x78].copy_from_slice(&1450u32.to_le_bytes());
        assert_eq!(map.read(&image, 15), Some(1450));
        assert!(!map.write(&mut image, 37, 6));
        assert!(!map.write(&mut image, 41, 0));
        assert!(!map.write(&mut image, 42, 0));
        assert_eq!(expected, image);
    }
}
#[test]
fn the_4_and_4_pro_store_the_manual_levels_in_reverse() {
    for (stored, mode, level) in [
        (0, 0, 0),
        (1, 1, 0),
        (6, 2, 0),
        (3, 3, 3),
        (4, 3, 2),
        (5, 3, 1),
    ] {
        assert_eq!(decode_four_mode(stored), Some((mode, level)));
        assert_eq!(encode_four_mode(mode, level), Some(stored));
    }
    assert_eq!(decode_four_mode(2), None);
    assert_eq!(encode_four_mode(3, 0), None);
}

#[test]
fn smartmi_writes_its_gesture_switch_and_gas_state_without_touching_the_rest() {
    let map = Layout::for_model(Model::Za1).unwrap();
    let mut image = patterned();
    let mut expected = image;
    assert!(map.write(&mut image, GESTURE_ENABLE, 1));
    expected[0x45] = 1;
    assert_eq!(map.read(&image, 3), Some(0x44));
    let state = core::array::from_fn(|i| i as u8);
    assert!(map.write_gas_state(&mut image, &state));
    expected[0x2e0..0x2f8].copy_from_slice(&state);
    assert_eq!(map.gas_state(&image), Some(state));
    for (i, &slot) in GAS_SLOTS.iter().enumerate() {
        assert_eq!(map.bytes(&image, slot), Some(&state[4 * i..4 * i + 4]));
    }
    assert!(
        !Layout::for_model(Model::Meb1)
            .unwrap()
            .write_gas_state(&mut image, &[0; 24])
    );
    assert!(!map.write_gas_state(&mut image[..0x2f7], &[0; 24]));
    assert!(!map.write(&mut image, 0x77, 0));
    assert_eq!(expected, image);
}

#[test]
fn stored_properties_use_the_documented_words_for_each_board() {
    use Property::*;
    let four = [
        Some(0xa4),
        Some(0xa8),
        Some(0xac),
        None,
        Some(0x98),
        Some(0xd4),
    ];
    for (model, expected) in [
        (
            Model::Mb3.expect_buffered(),
            [
                Some(0x248),
                None,
                None,
                Some(0x48),
                Some(0x1f0),
                Some(0x2e0),
            ],
        ),
        (Model::Meb1.expect_buffered(), [None; 6]),
        (Model::Mb5.expect_buffered(), four),
        (Model::Vb4.expect_buffered(), four),
        (
            Model::Za1.expect_buffered(),
            [
                Some(0x248),
                Some(0x24c),
                Some(0x250),
                Some(0x48),
                None,
                None,
            ],
        ),
    ] {
        let map = Layout::for_model(model.model()).unwrap();
        let properties = [
            CleanedAir,
            Pm25Sum,
            Pm25Samples,
            RunningSeconds,
            Country,
            TemperatureUnit,
        ];
        for (property, address) in properties.into_iter().zip(expected) {
            let actual = map.slot(property).map(|slot| {
                let field = map.field(slot).unwrap();
                assert_eq!(field.width, 4);
                assert!(field.writable);
                field.address
            });
            assert_eq!(actual, address, "{model:?} {property:?}");
        }
    }
}

#[test]
fn transfer_lengths_and_slot_ranges_include_sparse_and_read_only_fields() {
    for (model, bytes, slots) in [
        (Model::Mb3.expect_buffered(), 8192, 34),
        (Model::Meb1.expect_buffered(), 368, 15),
        (Model::Mb5.expect_buffered(), 256, 42),
        (Model::Vb4.expect_buffered(), 256, 42),
        (Model::Za1.expect_buffered(), 768, 64),
    ] {
        let map = Layout::for_model(model.model()).unwrap();
        assert_eq!(map.read_len(), bytes, "{model:?}");
        assert_eq!(map.slot_count(), slots, "{model:?}");
        assert!(map.field(slots - 1).is_some());
        assert!(map.field(slots).is_none());
        for slot in 0..slots {
            if let Some(field) = map.field(slot) {
                assert!(usize::from(field.address) + usize::from(field.width) <= bytes);
            }
        }
    }
    let gas = Layout::for_model(Model::Za1).unwrap();
    assert_eq!(gas.field(0x3f).unwrap().address, 0x1e0);
    assert_eq!(
        gas.record(0x38),
        Some([0x3a, 0x3b, 0x3c, 0x3d, 0x3e, 0x38].as_slice())
    );
}
