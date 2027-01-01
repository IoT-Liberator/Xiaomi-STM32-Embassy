//! Round-trip synthetic settings through product slots and check all untouched bytes.
use purifier_core::{Mode, Settings};
use purifier_profiles::{BufferedModel, Model, SettingsMap, SettingsMap::*, catalogue::Storage};
use purifier_storage::layout::{Layout, Stored, full_records};

const DEFAULT: Stored = Stored {
    settings: Settings {
        power: false,
        mode: Mode::Auto,
        fan_level: 1,
        favorite_level: 0,
        child_lock: false,
        buzzer: true,
        brightness: 2,
    },
    gestures: false,
    plasma: false,
    plasma_in_sleep: false,
    uv: false,
    ionizer: false,
    favorite_rpm: None,
};

fn record_images() -> impl Iterator<Item = (BufferedModel, SettingsMap)> {
    BufferedModel::all().filter_map(|model| match model.product().storage {
        Storage::Records(map) => Some((model, map)),
        Storage::Sparse(_) => None,
    })
}

fn prefix_images() -> impl Iterator<Item = (BufferedModel, SettingsMap)> {
    record_images().filter(|&(_, map)| map != FullRecords)
}

fn models_using(codec: SettingsMap) -> impl Iterator<Item = BufferedModel> {
    record_images().filter_map(move |(model, map)| (map == codec).then_some(model))
}

// Keep the bytes under test independent of the production marker constants.
fn mark(image: &mut [u8], map: SettingsMap) {
    let marker = match map {
        FullRecords => b"smartmi_air_ma4\0",
        FourRecords => b"smartmi_air_va2\0",
        CompactRecords | GasRecords => return,
    };
    image[0x20..0x30].copy_from_slice(marker);
}

fn unknown(map: SettingsMap) -> [u8; 0x300] {
    let mut image = [0xa5; 0x300];
    mark(&mut image, map);
    image
}

// The same RPM record can be paired with different motors. The expected
// speeds come from independent nominal fixtures, never the active table.
struct FavoriteRpm {
    level_0: u16,
    level_6: u16,
}

fn nominal(model: BufferedModel) -> FavoriteRpm {
    let (level_0, level_6) = match model.model() {
        Model::Mb3 => (390, 1360),
        Model::Mb5 => (450, 1450),
        Model::Vb4 => (490, 1280),
        _ => panic!("missing nominal Favorite RPM fixture for {model:?}"),
    };
    FavoriteRpm { level_0, level_6 }
}

fn requested(model: BufferedModel, map: SettingsMap) -> Stored {
    let manual = model.product().motor.manual_rpm.is_some();
    Stored {
        settings: Settings {
            power: true,
            mode: if manual { Mode::Manual } else { Mode::Favorite },
            fan_level: if manual { 3 } else { 1 },
            favorite_level: 6,
            child_lock: map != GasRecords,
            buzzer: false,
            brightness: 0,
        },
        gestures: map == GasRecords,
        plasma: map == CompactRecords,
        plasma_in_sleep: map == CompactRecords,
        uv: map == CompactRecords,
        ionizer: map == FourRecords,
        favorite_rpm: (map == FourRecords).then(|| nominal(model).level_6),
    }
}

#[test]
fn registered_products_use_the_expected_record_formats() {
    for (model, expected, manual) in [
        (Model::Mb3, FullRecords, true),
        (Model::Meb1, CompactRecords, true),
        (Model::Mb5, FourRecords, true),
        (Model::Vb4, FourRecords, true),
        (Model::Za1, GasRecords, false),
    ] {
        assert!(
            record_images().any(|(m, map)| m.model() == model && map == expected),
            "{model:?}"
        );
        assert_eq!(Layout::for_model(model), Some(Layout::new(expected)));
        assert_eq!(
            model.product().motor.manual_rpm.is_some(),
            manual,
            "{model:?}"
        );
    }
}

#[test]
fn brightness_words_follow_the_eeprom_map_in_both_directions() {
    for (model, codec) in record_images() {
        let (slot, words) = match codec {
            FullRecords => (3, [2, 1, 0]),
            CompactRecords => (4, [0, 1, 2]),
            FourRecords => (34, [0, 1, 2]),
            GasRecords => (0x1c, [2, 1, 0]),
        };
        let map = Layout::new(codec);
        let mut image = [0xff; full_records::SIZE];
        mark(&mut image, codec);
        let mut before = DEFAULT;
        for (level, word) in (0..=2).zip(words) {
            let mut next = before;
            next.settings.brightness = level;
            assert!(next.update(model, &mut image, &before));
            assert_eq!(map.read(&image, slot), Some(word), "{model:?}");
            let decoded = Stored::decode(model, &image, before).unwrap();
            assert_eq!(decoded.settings.brightness, level, "{model:?}");
            before = next;
        }
        assert!(map.write(&mut image, slot, 3));
        assert_eq!(
            Stored::decode(model, &image, DEFAULT)
                .unwrap()
                .settings
                .brightness,
            DEFAULT.settings.brightness
        );
        assert_eq!(map.read(&image, slot), Some(3));
    }
}

#[test]
fn first_favorite_initializes_only_a_verified_erased_slot() {
    for (model, map) in prefix_images() {
        let layout = Layout::new(map);
        let desired = requested(model, map);
        let mut bytes = unknown(map);
        assert!(!layout.favorite_erased(&[]));
        assert!(!layout.favorite_erased(&bytes));
        assert!(!desired.initialize_favorite(model, &mut bytes));
        assert_eq!(bytes, unknown(map));
        bytes.fill(0xff);
        if map == FourRecords {
            assert!(!desired.initialize_favorite(model, &mut bytes));
            mark(&mut bytes, map);
        }
        assert!(layout.favorite_erased(&bytes));
        assert!(desired.initialize_favorite(model, &mut bytes));
        assert!(!layout.favorite_erased(&bytes));
        assert!(!DEFAULT.initialize_favorite(model, &mut bytes));
        let saved = Stored::decode(model, &bytes, DEFAULT).unwrap();
        assert_eq!(
            saved.settings.favorite_level,
            desired.settings.favorite_level
        );
        assert_eq!(saved.favorite_rpm, desired.favorite_rpm);
        assert_eq!(
            Stored {
                settings: Settings {
                    favorite_level: 0,
                    ..saved.settings
                },
                favorite_rpm: None,
                ..saved
            },
            DEFAULT
        );
    }
}

#[test]
fn nothing_is_written_for_unchanged_or_unsupported_settings() {
    for (model, map) in prefix_images() {
        let mut image = unknown(map);
        let before = Stored::decode(model, &image, DEFAULT).unwrap();
        assert_eq!(before, DEFAULT);
        assert!(!before.update(model, &mut image, &before));
        let mut next = before;
        match map {
            FullRecords => unreachable!("a full image cannot be read as a prefix"),
            CompactRecords => next.ionizer = true,
            FourRecords => {
                next.settings.fan_level = 3;
                next.uv = true;
            }
            GasRecords => {
                next.settings.child_lock = true;
                next.plasma = true;
            }
        }
        assert!(!next.update(model, &mut image, &before));
        assert_eq!(image, unknown(map));
    }
}

#[test]
fn a_changed_setting_touches_only_its_bytes_and_reads_back() {
    for (model, map) in prefix_images() {
        let mut image = unknown(map);
        let mut expected = image;
        let next = requested(model, map);
        assert!(next.update(model, &mut image, &DEFAULT));
        match map {
            FullRecords => unreachable!("a full image cannot be read as a prefix"),
            CompactRecords => {
                expected[..4].copy_from_slice(&[1, 3, 6, 3]);
                for (offset, value) in [
                    (0x20, 0),
                    (0x40, 0),
                    (0x60, 1),
                    (0x80, 1),
                    (0x81, 1),
                    (0x160, 0),
                ] {
                    expected[offset] = value;
                }
            }
            FourRecords => {
                expected[0x40] = 3;
                let rpm = u32::from(nominal(model).level_6);
                for (addr, v) in [
                    (0x44, 0),
                    (0x4c, 1),
                    (0x54, 1),
                    (0x74, rpm),
                    (0xc0, 0),
                    (0xc4, 1),
                ] {
                    expected[addr..addr + 4].copy_from_slice(&v.to_le_bytes());
                }
            }
            GasRecords => {
                for (offset, value) in [
                    (0x40, 2),
                    (0x44, 6),
                    (0x45, 1),
                    (0x46, 0),
                    (0x1e0, 1),
                    (0x2a4, 2),
                ] {
                    expected[offset] = value;
                }
            }
        }
        assert_eq!(image, expected, "{model:?}");
        assert_eq!(Stored::decode(model, &image, DEFAULT), Some(next));
        assert!(!next.update(model, &mut image, &DEFAULT));
        let back = Stored {
            favorite_rpm: (map == FourRecords).then(|| nominal(model).level_0),
            ..DEFAULT
        };
        assert!(back.update(model, &mut image, &next));
        assert_eq!(Stored::decode(model, &image, DEFAULT), Some(back));
    }
}

#[test]
fn favorite_speed_outside_the_range_is_ignored() {
    for model in models_using(FourRecords) {
        for (stored, kept) in [
            (199, None),
            (200, Some(200)),
            (2300, Some(2300)),
            (2301, None),
            (70_000, None),
            (u32::MAX, None),
        ] {
            let mut image = unknown(FourRecords);
            assert!(Layout::new(FourRecords).write(&mut image, 15, stored));
            let read = Stored::decode(model, &image, DEFAULT).unwrap();
            assert_eq!(read.favorite_rpm, kept, "{model:?} {stored}");
            assert_eq!(
                read.settings.favorite_level,
                DEFAULT.settings.favorite_level
            );
        }
    }
}

#[test]
fn a_new_level_in_manual_rewrites_the_stored_mode() {
    for model in models_using(FourRecords) {
        let mut image = unknown(FourRecords);
        let before = requested(model, FourRecords);
        assert!(before.update(model, &mut image, &DEFAULT));
        let mut next = before;
        next.settings.fan_level = 1;
        let mut expected = image;
        expected[0x40] = 5;
        assert!(next.update(model, &mut image, &before));
        assert_eq!(expected, image);
        assert_eq!(Stored::decode(model, &image, DEFAULT), Some(next));
    }
}

#[test]
fn an_invalid_value_falls_back_alone_and_is_not_repaired() {
    for model in models_using(FourRecords) {
        let mut image = unknown(FourRecords);
        let map = Layout::new(FourRecords);
        // Use the other calibration's level 6. The RPM is valid but has
        // no matching preset on this motor.
        let off_table = models_using(FourRecords)
            .map(|other| nominal(other).level_6)
            .find(|&rpm| rpm != nominal(model).level_6)
            .expect("two distinct nominal RPM fixtures");
        assert!(map.write(&mut image, 0, 6));
        assert!(map.write(&mut image, 1, 77));
        assert!(map.write(&mut image, 5, 1));
        assert!(map.write(&mut image, 15, u32::from(off_table)));
        assert!(map.write(&mut image, 34, 8));
        let before = Stored::decode(model, &image, DEFAULT).unwrap();
        assert_eq!(
            before.settings,
            Settings {
                mode: Mode::Favorite,
                power: true,
                ..DEFAULT.settings
            }
        );
        assert_eq!(before.favorite_rpm, Some(off_table));
        let mut next = before;
        next.ionizer = true;
        let mut expected = image;
        expected[0xc4..0xc8].copy_from_slice(&1u32.to_le_bytes());
        assert!(next.update(model, &mut image, &before));
        assert_eq!(image, expected);
        image[0x2f] = 1;
        assert!(Stored::decode(model, &image, DEFAULT).is_none());
        assert!(!DEFAULT.update(model, &mut image, &next));
    }
}

#[test]
fn a_motor_without_manual_levels_rejects_manual_mode() {
    let mut bad = DEFAULT;
    bad.settings.mode = Mode::Manual;
    for (model, map) in prefix_images().filter(|(m, _)| m.product().motor.manual_rpm.is_none()) {
        assert!(!bad.update(model, &mut unknown(map), &DEFAULT));
    }
}

#[test]
fn full_record_words_survive_while_power_and_manual_level_change() {
    let mut image = [0xff; full_records::SIZE];
    mark(&mut image, FullRecords);
    for (offset, value) in [(0x244, 8449_u32 * 3600), (0x40, 4), (0x1e0, 1), (0x50, 0)] {
        image[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }
    for model in models_using(FullRecords) {
        let mut image = image;
        image[0x218..0x21c].copy_from_slice(&u32::from(nominal(model).level_6).to_le_bytes());
        for (prefix, _) in prefix_images() {
            assert!(Stored::decode(prefix, &image, DEFAULT).is_none());
        }
        let before = Stored::decode(model, &image, DEFAULT).unwrap();
        assert_eq!(before.settings.mode, Mode::Manual);
        assert_eq!(before.settings.fan_level, 2);
        assert_eq!(before.settings.favorite_level, 6);
        assert_eq!(before.settings.brightness, 2);
        assert!(before.settings.power);
        let mut next = before;
        next.settings.fan_level = 3;
        next.settings.power = false;
        let mut expected = image;
        expected[0x40] = 2;
        expected[0x1e0] = 0;
        assert!(next.update(model, &mut image, &before));
        assert_eq!(image, expected);
        assert_eq!(Stored::decode(model, &image, DEFAULT), Some(next));
    }
}

/// A power cut between two distinct settings can leave either field new.
/// Check both orders, with a reboot and a retry of the remaining field.
/// This models complete field writes, without assuming multi-field atomicity.
#[test]
fn a_restart_between_power_and_buzzer_writes_preserves_each_completed_field() {
    for (model, map) in record_images() {
        let mut initial = [0xff; full_records::SIZE];
        let len = Layout::new(map).prefix_len();
        let initial = &mut initial[..len];
        mark(initial, map);
        let mut end = DEFAULT;
        end.settings.power = true;
        end.settings.buzzer = false;
        assert!(DEFAULT.update(model, initial, &end));
        let base = Stored::decode(model, initial, DEFAULT).unwrap();
        assert!(!base.settings.power && base.settings.buzzer);
        end = base;
        end.settings.power = true;
        end.settings.buzzer = false;
        let mut complete = initial.to_vec();
        assert!(end.update(model, &mut complete, &base));
        for power_first in [true, false] {
            let mut first = base;
            if power_first {
                first.settings.power = true;
            } else {
                first.settings.buzzer = false;
            }
            let mut partial = initial.to_vec();
            assert!(first.update(model, &mut partial, &base));
            let recovered = Stored::decode(model, &partial, DEFAULT).unwrap();
            assert_eq!(recovered, first, "{model:?}");
            assert!(end.update(model, &mut partial, &recovered));
            assert_eq!(partial, complete, "{model:?}");
        }
    }
}

#[test]
fn an_indexed_favorite_cannot_inherit_the_boot_profiles_rpm_override() {
    for (model, map) in record_images() {
        let address = match map {
            CompactRecords => 2,
            GasRecords => 0x44,
            FullRecords | FourRecords => continue,
        };
        let defaults = Stored {
            favorite_rpm: Some(470),
            ..DEFAULT
        };
        let mut bytes = unknown(map);
        bytes[address] = 6;
        let restored = Stored::decode(model, &bytes, defaults).unwrap();
        assert_eq!(restored.settings.favorite_level, 6);
        assert_eq!(restored.favorite_rpm, None, "{model:?}");
    }
}

#[test]
fn an_invalid_brightness_cannot_admit_or_write_a_settings_group() {
    for (model, map) in prefix_images() {
        let layout = Layout::new(map);
        let mut bytes = [0xff; 0x300];
        mark(&mut bytes, map);
        let original = bytes;
        let mut invalid = requested(model, map);
        invalid.settings.brightness = 3;
        assert!(layout.favorite_erased(&bytes));
        assert!(Stored::decode(model, &bytes, invalid).is_none());
        assert_eq!(invalid.favorite_slot(model), None);
        assert!(!invalid.initialize_favorite(model, &mut bytes));
        assert!(!invalid.update(model, &mut bytes, &DEFAULT));
        assert_eq!(bytes, original);
    }
}
