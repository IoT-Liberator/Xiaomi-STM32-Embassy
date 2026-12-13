//! Checks against a real captured EEPROM image from the owner's private evidence bundle.
//!
//! The bundle is never in git and never on CI. Without it these tests print one `SKIP:` line and
//! pass. Nothing here asserts or prints a captured value: only layout facts that hold for every
//! device running stock v17, with failures reported as offsets and field names.

use std::path::{Path, PathBuf};

use eeprom_3h::fields::{self, FieldInfo};
use eeprom_3h::{Image, SIZE, UNKNOWN_REGIONS, V17_STORED_VERSION};

const IMAGE_ENV: &str = "AP3H_EEPROM_IMAGE";
const BUNDLE_ENV: &str = "AP3H_EVIDENCE_DIR";
/// `mcu/crates/eeprom-3h` is three levels below the repository root, where the bundle is mounted.
const SEARCH_LEVELS: usize = 3;
const IMAGE_IN_BUNDLE: &str = "analysis/v21-rollback/eeprom-historical.bin";

#[derive(Debug, PartialEq, Eq)]
enum Located {
    /// An image file to test.
    Found(PathBuf),
    /// Nothing configured and nothing found: skip.
    Absent,
    /// A variable points at something that is not there: fail, so a typo cannot pass as a skip.
    Misconfigured(String),
}

/// Pure lookup so that the skip and failure paths are themselves testable. The upward search covers the
/// crate directory and `SEARCH_LEVELS` directories above it, i.e. up to the repository root and no further.
fn locate(image_env: Option<&Path>, bundle_env: Option<&Path>, search_from: &Path) -> Located {
    if let Some(file) = image_env {
        return if file.is_file() {
            Located::Found(file.into())
        } else {
            Located::Misconfigured(format!("{IMAGE_ENV} is set but is not a file"))
        };
    }
    if let Some(bundle) = bundle_env {
        let file = bundle.join(IMAGE_IN_BUNDLE);
        return if file.is_file() {
            Located::Found(file)
        } else {
            Located::Misconfigured(format!(
                "{BUNDLE_ENV} is set but {IMAGE_IN_BUNDLE} is missing in it"
            ))
        };
    }
    search_from
        .ancestors()
        .take(SEARCH_LEVELS + 1)
        .map(|dir| dir.join(".evidence").join(IMAGE_IN_BUNDLE))
        .find(|file| file.is_file())
        .map_or(Located::Absent, Located::Found)
}

/// The captured image, or `None` after printing the skip line.
fn captured() -> Option<Image> {
    let var = |name| std::env::var_os(name).map(PathBuf::from);
    match locate(
        var(IMAGE_ENV).as_deref(),
        var(BUNDLE_ENV).as_deref(),
        Path::new(env!("CARGO_MANIFEST_DIR")),
    ) {
        Located::Found(file) => {
            let bytes = std::fs::read(&file)
                .unwrap_or_else(|e| panic!("cannot read the captured image: {e}"));
            Some(
                Image::from_bytes(&bytes)
                    .unwrap_or_else(|e| panic!("captured image rejected: {e}")),
            )
        }
        Located::Absent => {
            eprintln!(
                "SKIP: private evidence bundle not found; captured-image checks not run (set {BUNDLE_ENV} to the bundle root or {IMAGE_ENV} to an 8192-byte image)"
            );
            None
        }
        Located::Misconfigured(why) => panic!("{why}"),
    }
}

/// Offsets where two images differ, for failure messages that must not show content.
fn differing(a: &Image, b: &Image) -> Vec<String> {
    (0..SIZE)
        .filter(|&i| a.as_bytes()[i] != b.as_bytes()[i])
        .map(|i| format!("{i:#06x}"))
        .collect()
}

#[test]
fn locate_skips_fails_or_finds() {
    let root = std::env::temp_dir().join(format!("eeprom-3h-locate-{}", std::process::id()));
    let nested = root.join("mcu/crates/eeprom-3h");
    std::fs::create_dir_all(&nested).unwrap();
    let missing = root.join("nope.bin");

    // The temp directory may itself be inside a checkout that has the bundle: the bounded search must not see it.
    assert_eq!(locate(None, None, &nested), Located::Absent);
    assert!(matches!(
        locate(Some(&missing), None, &nested),
        Located::Misconfigured(_)
    ));
    assert!(matches!(
        locate(None, Some(&root), &nested),
        Located::Misconfigured(_)
    ));

    let image = root.join(".evidence").join(IMAGE_IN_BUNDLE);
    std::fs::create_dir_all(image.parent().unwrap()).unwrap();
    std::fs::write(&image, [0xFF; 4]).unwrap();
    assert_eq!(locate(None, None, &nested), Located::Found(image.clone()));
    assert_eq!(
        locate(None, Some(&root.join(".evidence")), &nested),
        Located::Found(image.clone())
    );
    assert_eq!(
        locate(Some(&image), Some(&missing), &nested),
        Located::Found(image)
    );

    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn typed_round_trips_preserve_every_byte() {
    let Some(image) = captured() else { return };

    let mut rewritten = image.clone();
    rewritten.write(&image.read());
    let changed = differing(&image, &rewritten);
    assert!(
        changed.is_empty(),
        "write(read()) changed offsets {changed:?}"
    );

    let reparsed = Image::from_bytes(image.as_bytes()).unwrap();
    assert!(
        differing(&image, &reparsed).is_empty(),
        "from_bytes/as_bytes is not the identity"
    );

    // A record decoded from the capture, stored into an erased device and read back, is the same record.
    let mut fresh = Image::blank();
    fresh.write(&image.read());
    assert!(
        fresh.read() == image.read(),
        "record does not survive a store into a blank image"
    );
    let owned = |i: usize| {
        fields::ALL
            .iter()
            .any(|f| f.record_owned && f.range().contains(&i))
    };
    let leaked: Vec<String> = (0..SIZE)
        .filter(|&i| !owned(i) && fresh.as_bytes()[i] != 0xFF)
        .map(|i| format!("{i:#06x}"))
        .collect();
    assert!(
        leaked.is_empty(),
        "write touched bytes outside Record fields at {leaked:?}"
    );
}

/// `set(f, get(f))` must not change the image.
fn unchanged_by_set_of_get<V: eeprom_3h::Value>(image: &Image, field: eeprom_3h::Field<V>) {
    let mut copy = image.clone();
    copy.set(field, &image.get(field));
    let changed = differing(image, &copy);
    assert!(
        changed.is_empty(),
        "set(get()) of {} changed offsets {changed:?}",
        field.info().name
    );
}

#[test]
fn every_field_including_aliases_round_trips() {
    let Some(image) = captured() else { return };
    unchanged_by_set_of_get(&image, fields::MARKER);
    unchanged_by_set_of_get(&image, fields::MODE);
    unchanged_by_set_of_get(&image, fields::USE_TIME);
    unchanged_by_set_of_get(&image, fields::APP_EXTRA);
    unchanged_by_set_of_get(&image, fields::LED_LEVEL);
    unchanged_by_set_of_get(&image, fields::I2C_RECOVERIES);
    unchanged_by_set_of_get(&image, fields::RUN_STATE);
    unchanged_by_set_of_get(&image, fields::STORED_VERSION);
    unchanged_by_set_of_get(&image, fields::CHILD_LOCK);
    unchanged_by_set_of_get(&image, fields::COUNTRY);
    unchanged_by_set_of_get(&image, fields::AQI_THRESHOLD_GOOD_H);
    unchanged_by_set_of_get(&image, fields::LED_STATE);
    unchanged_by_set_of_get(&image, fields::FAVORITE_SPEED);
    unchanged_by_set_of_get(&image, fields::FILTER_USE);
    unchanged_by_set_of_get(&image, fields::PURIFY_VOLUME);
    unchanged_by_set_of_get(&image, fields::AQI_SUM);
    unchanged_by_set_of_get(&image, fields::AQI_SAMPLES);
    unchanged_by_set_of_get(&image, fields::FILTER_MAX_TIME);
    unchanged_by_set_of_get(&image, fields::COLA0);
    unchanged_by_set_of_get(&image, fields::COLA1);
    unchanged_by_set_of_get(&image, fields::BEEP_STATE);
    unchanged_by_set_of_get(&image, fields::DATA_RESET);
    unchanged_by_set_of_get(&image, fields::SUBMODE);
    for speed in fields::LEVEL_SPEED {
        unchanged_by_set_of_get(&image, speed);
    }
}

#[test]
fn firmware_wide_facts_hold() {
    let Some(image) = captured() else { return };
    assert!(
        image.has_model_marker(),
        "v17 model marker missing at {:#06x}",
        fields::MARKER.info().address
    );
    assert!(
        image.get(fields::STORED_VERSION).raw() <= V17_STORED_VERSION,
        "stored version is newer than v17"
    );
}

#[test]
fn every_programmed_byte_is_accounted_for() {
    let Some(image) = captured() else { return };
    let known = |i: usize| {
        fields::ALL
            .iter()
            .map(FieldInfo::range)
            .chain(UNKNOWN_REGIONS.iter().map(eeprom_3h::Region::range))
            .any(|r| r.contains(&i))
    };
    let stray: Vec<String> = (0..SIZE)
        .filter(|&i| image.as_bytes()[i] != 0xFF && !known(i))
        .map(|i| format!("{i:#06x}"))
        .collect();
    assert!(
        stray.is_empty(),
        "programmed bytes outside every known field and unknown region at {stray:?}"
    );
}
