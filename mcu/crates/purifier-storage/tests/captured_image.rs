//! Reads a local EEPROM image of a unit with v17 through the code that ships.
//!
//! Set `AP3H_EEPROM_IMAGE` to a file of 8192 bytes. Without it the test prints a `SKIP:` line
//! and passes. A capture belongs to a device: failures name fields and offsets, never content.
use purifier_storage::layout::full_records::{Cell, SIZE, recognises};
use std::ops::{Range, RangeInclusive};

const IMAGE_ENV: &str = "AP3H_EEPROM_IMAGE";

/// Where v17 keeps something, from `docs/apps/purifier/eeprom-layout.md`, sections 2 and 4.
const USED: [Range<usize>; 12] = [
    0x0020..0x0030,
    0x0040..0x005C,
    0x0060..0x01FC,
    0x0200..0x021C,
    0x0220..0x023C,
    0x0240..0x0254,
    0x0260..0x0278,
    0x0280..0x029C,
    0x02A0..0x02B0,
    0x02C0..0x02D0,
    0x02E0..0x0300,
    0x1FE0..0x1FE4,
];

fn captured() -> Option<Vec<u8>> {
    let Some(file) = std::env::var_os(IMAGE_ENV) else {
        eprintln!("SKIP: no captured image (set {IMAGE_ENV} to one)");
        return None;
    };
    Some(std::fs::read(file).unwrap_or_else(|e| panic!("cannot read {IMAGE_ENV}: {e}")))
}

fn word(image: &[u8], cell: Cell) -> u32 {
    let (_, address, _) = Cell::mapping(cell.index()).unwrap();
    let at = usize::from(address);
    u32::from_le_bytes(image[at..at + 4].try_into().unwrap())
}

#[test]
fn a_captured_image_is_recognised_and_its_settings_are_in_range() {
    let Some(image) = captured() else { return };
    assert!(recognises(&image), "wrong length or no model marker");
    let speeds = (0..6).map(|i| (Cell::level_speed(i), 300..=2200));
    let settings: [(Cell, RangeInclusive<u32>); 6] = [
        (Cell::MODE, 0..=6),
        (Cell::LED_LEVEL, 0..=2),
        (Cell::CHILD_LOCK, 0..=1),
        (Cell::AQI_GOOD, 36..=114),
        (Cell::FAVORITE_SPEED, 300..=2200),
        (Cell::FILTER_MAX, 2000..=6000),
    ];
    for (cell, range) in settings.into_iter().chain(speeds) {
        let stored = word(&image, cell);
        // A word that was never written holds only ones.
        let name = Cell::mapping(cell.index()).unwrap().0;
        assert!(
            stored == u32::MAX || range.contains(&stored),
            "{name} is out of range"
        );
    }
}

#[test]
fn a_captured_image_holds_nothing_outside_the_documented_fields() {
    let Some(image) = captured() else { return };
    assert_eq!(image.len(), SIZE);
    let ours = [Cell::FILTER_ID_LO, Cell::FILTER_ID_HI].map(|cell| {
        let at = usize::from(Cell::mapping(cell.index()).unwrap().1);
        at..at + 4
    });
    let known = |i: usize| USED.iter().chain(&ours).any(|r| r.contains(&i));
    let stray: Vec<String> = (0..SIZE)
        .filter(|&i| image[i] != 0xFF && !known(i))
        .map(|i| format!("{i:#06x}"))
        .collect();
    assert!(stray.is_empty(), "programmed bytes at {stray:?}");
}
