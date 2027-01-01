//! Round-trip synthetic settings through product slots and check all untouched bytes.
use purifier_core::{Mode, Settings};
use purifier_profiles::{BufferedModel, Hardware, Model};
const VB4: BufferedModel = Model::Vb4.expect_buffered();
const ZA1: BufferedModel = Model::Za1.expect_buffered();

use purifier_storage::layout::{FOUR_MARKER, Layout, Stored, full_records};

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

fn small_images() -> impl Iterator<Item = BufferedModel> {
    BufferedModel::all().filter(|model| model.hardware() != Hardware::AcM6B01)
}

fn has_four_layout(model: BufferedModel) -> bool {
    matches!(model.hardware(), Hardware::Mb5Board | Hardware::AcM15ScB01)
}

fn unknown(model: BufferedModel) -> [u8; 0x300] {
    let mut image = [0xa5; 0x300];
    if has_four_layout(model) {
        image[0x20..0x30].copy_from_slice(&FOUR_MARKER);
    }
    image
}
fn requested(model: BufferedModel) -> Stored {
    let hardware = model.hardware();
    let manual = hardware != Hardware::Za1Board;
    Stored {
        settings: Settings {
            power: true,
            mode: if manual { Mode::Manual } else { Mode::Favorite },
            fan_level: if manual { 3 } else { 1 },
            favorite_level: 6,
            child_lock: manual,
            buzzer: false,
            brightness: 0,
        },
        gestures: hardware == Hardware::Za1Board,
        plasma: hardware == Hardware::Meb1Board,
        plasma_in_sleep: hardware == Hardware::Meb1Board,
        uv: hardware == Hardware::Meb1Board,
        ionizer: has_four_layout(model),
        favorite_rpm: match model.hardware() {
            Hardware::Mb5Board => Some(1450),
            Hardware::AcM15ScB01 => Some(1280),
            _ => None,
        },
    }
}

#[test]
fn brightness_words_follow_the_eeprom_map_in_both_directions() {
    for (model, slot, words) in [
        (Model::Mb3.expect_buffered(), 3, [2, 1, 0]),
        (Model::Meb1.expect_buffered(), 4, [0, 1, 2]),
        (Model::Mb5.expect_buffered(), 34, [0, 1, 2]),
        (Model::Vb4.expect_buffered(), 34, [0, 1, 2]),
        (Model::Za1.expect_buffered(), 0x1c, [2, 1, 0]),
    ] {
        let map = Layout::for_model(model.model()).unwrap();
        let mut image = [0xff; full_records::SIZE];
        match model.model() {
            Model::Mb3 => image[0x20..0x30].copy_from_slice(b"smartmi_air_ma4\0"),
            Model::Mb5 | Model::Vb4 => image[0x20..0x30].copy_from_slice(&FOUR_MARKER),
            _ => {}
        }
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
    for model in small_images() {
        let layout = Layout::for_model(model.model()).unwrap();
        let desired = requested(model);
        let mut bytes = unknown(model);
        assert!(!layout.favorite_erased(&[]));
        assert!(!layout.favorite_erased(&bytes));
        assert!(!desired.initialize_favorite(model, &mut bytes));
        assert_eq!(bytes, unknown(model));
        bytes.fill(0xff);
        if has_four_layout(model) {
            assert!(!desired.initialize_favorite(model, &mut bytes));
            bytes[0x20..0x30].copy_from_slice(&FOUR_MARKER);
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
    for model in small_images() {
        let mut image = unknown(model);
        let before = Stored::decode(model, &image, DEFAULT).unwrap();
        assert_eq!(before, DEFAULT);
        assert!(!before.update(model, &mut image, &before));
        let mut next = before;
        match model.hardware() {
            Hardware::AcM6B01 => unreachable!("the 3H has its own full-size image test"),
            Hardware::Meb1Board => next.ionizer = true,
            Hardware::Mb5Board | Hardware::AcM15ScB01 => {
                next.settings.fan_level = 3;
                next.uv = true;
            }
            Hardware::Za1Board => {
                next.settings.child_lock = true;
                next.plasma = true;
            }
        }
        assert!(!next.update(model, &mut image, &before));
        assert_eq!(image, unknown(model));
    }
}

#[test]
fn a_changed_setting_touches_only_its_bytes_and_reads_back() {
    for model in small_images() {
        let mut image = unknown(model);
        let mut expected = image;
        let next = requested(model);
        assert!(next.update(model, &mut image, &DEFAULT));
        match model.hardware() {
            Hardware::AcM6B01 => unreachable!("the 3H has its own full-size image test"),
            Hardware::Meb1Board => {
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
            Hardware::Mb5Board | Hardware::AcM15ScB01 => {
                expected[0x40] = 3;
                let rpm: u32 = if model.hardware() == Hardware::Mb5Board {
                    1450
                } else {
                    1280
                };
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
            Hardware::Za1Board => {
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
            favorite_rpm: match model.hardware() {
                Hardware::Mb5Board => Some(450),
                Hardware::AcM15ScB01 => Some(490),
                _ => None,
            },
            ..DEFAULT
        };
        assert!(back.update(model, &mut image, &next));
        assert_eq!(Stored::decode(model, &image, DEFAULT), Some(back));
    }
}
#[test]
fn favorite_speed_outside_the_range_is_ignored() {
    for (stored, kept) in [
        (199, None),
        (200, Some(200)),
        (2300, Some(2300)),
        (2301, None),
        (70_000, None),
        (u32::MAX, None),
    ] {
        let mut image = unknown(VB4);
        assert!(
            Layout::for_model(VB4.model())
                .unwrap()
                .write(&mut image, 15, stored)
        );
        let read = Stored::decode(VB4, &image, DEFAULT).unwrap();
        assert_eq!(read.favorite_rpm, kept, "{stored}");
        assert_eq!(
            read.settings.favorite_level,
            DEFAULT.settings.favorite_level
        );
    }
}
#[test]
fn a_new_level_in_manual_rewrites_the_stored_mode() {
    for model in small_images().filter(|m| has_four_layout(*m)) {
        let mut image = unknown(model);
        let before = requested(model);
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
    let mut image = unknown(VB4);
    let map = Layout::for_model(VB4.model()).unwrap();
    assert!(map.write(&mut image, 0, 6));
    assert!(map.write(&mut image, 1, 77));
    assert!(map.write(&mut image, 5, 1));
    assert!(map.write(&mut image, 15, 1450)); // valid only for the other model
    assert!(map.write(&mut image, 34, 8));
    let before = Stored::decode(VB4, &image, DEFAULT).unwrap();
    assert_eq!(
        before.settings,
        Settings {
            mode: Mode::Favorite,
            power: true,
            ..DEFAULT.settings
        }
    );
    // A speed that is no level of this model is still the favorite speed.
    assert_eq!(before.favorite_rpm, Some(1450));
    let mut next = before;
    next.ionizer = true;
    let mut expected = image;
    expected[0xc4..0xc8].copy_from_slice(&1u32.to_le_bytes());
    assert!(next.update(VB4, &mut image, &before));
    assert_eq!(image, expected);
    image[0x2f] = 1;
    assert!(Stored::decode(VB4, &image, DEFAULT).is_none());
    assert!(!DEFAULT.update(VB4, &mut image, &next));
    let mut bad = DEFAULT;
    bad.settings.mode = Mode::Manual;
    assert!(!bad.update(ZA1, &mut unknown(ZA1), &DEFAULT));
}

#[test]
fn three_h_v17_words_survive_while_power_and_manual_level_change() {
    let mut image = [0xff; full_records::SIZE];
    image[0x20..0x30].copy_from_slice(b"smartmi_air_ma4\0");
    for (offset, value) in [
        (0x244, 8449_u32 * 3600),
        (0x218, 1360),
        (0x40, 4),
        (0x1e0, 1),
        (0x50, 0),
    ] {
        image[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }
    for model in BufferedModel::all().filter(|m| m.hardware() == Hardware::AcM6B01) {
        let mut image = image;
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
    for model in small_images() {
        assert!(Stored::decode(model, &image, DEFAULT).is_none());
    }
}

/// A power cut between two distinct settings can leave either field new.
/// Check both orders, with a reboot and a retry of the remaining field.
/// This models complete field writes, without assuming multi-field atomicity.
#[test]
fn a_restart_between_power_and_buzzer_writes_preserves_each_completed_field() {
    for model in BufferedModel::all() {
        let mut initial = [0xff; full_records::SIZE];
        let len = Layout::for_model(model.model()).unwrap().prefix_len();
        let initial = &mut initial[..len];
        if model.hardware() == Hardware::AcM6B01 {
            initial[0x20..0x30].copy_from_slice(b"smartmi_air_ma4\0");
        } else if has_four_layout(model) {
            initial[0x20..0x30].copy_from_slice(&FOUR_MARKER);
        }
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
    for model in [Model::Meb1.expect_buffered(), Model::Za1.expect_buffered()] {
        let defaults = Stored {
            favorite_rpm: Some(470),
            ..DEFAULT
        };
        let mut bytes = unknown(model);
        let address = if model == Model::Meb1.expect_buffered() {
            2
        } else {
            0x44
        };
        bytes[address] = 6;
        let restored = Stored::decode(model, &bytes, defaults).unwrap();
        assert_eq!(restored.settings.favorite_level, 6);
        assert_eq!(restored.favorite_rpm, None, "{model:?}");
    }
}

#[test]
fn an_invalid_brightness_cannot_admit_or_write_a_settings_group() {
    for model in small_images() {
        let layout = Layout::for_model(model.model()).unwrap();
        let mut bytes = [0xff; 0x300];
        if has_four_layout(model) {
            bytes[0x20..0x30].copy_from_slice(&FOUR_MARKER);
        }
        let original = bytes;
        let mut invalid = requested(model);
        invalid.settings.brightness = 3;
        assert!(layout.favorite_erased(&bytes));
        assert!(Stored::decode(model, &bytes, invalid).is_none());
        assert_eq!(invalid.favorite_slot(model), None);
        assert!(!invalid.initialize_favorite(model, &mut bytes));
        assert!(!invalid.update(model, &mut bytes, &DEFAULT));
        assert_eq!(bytes, original);
    }
}
