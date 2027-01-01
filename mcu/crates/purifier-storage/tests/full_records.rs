//! Independent address expectations from `docs/apps/purifier/eeprom-layout.md`.
use purifier_profiles::Model;
use purifier_storage::layout::{
    Layout, UsageCounter,
    full_records::{COLA, Cell},
};

fn address(cell: Cell) -> u16 {
    Cell::mapping(cell.index()).unwrap().1
}

#[test]
fn each_cell_is_the_word_of_the_layout_document() {
    for (cell, at) in [
        (Cell::FILTER_USE, 0x0244),
        (Cell::USE_TIME, 0x0048),
        (Cell::MODE, 0x0040),
        (Cell::LED_LEVEL, 0x0050),
        (Cell::RUN_STATE, 0x01E0),
        (Cell::CHILD_LOCK, 0x01E8),
        (Cell::BEEP, 0x1FE0),
        (Cell::COUNTRY, 0x01F0),
        (Cell::AQI_GOOD, 0x01F4),
        (Cell::FAVORITE_SPEED, 0x0218),
        (Cell::FILTER_MAX, 0x0298),
        (Cell::APP_EXTRA, 0x004C),
        (Cell::PURIFY_VOLUME, 0x0248),
        (Cell::AQI_SUM, 0x024C),
        (Cell::AQI_SAMPLES, 0x0250),
        (Cell::TEMP_UNIT, 0x02E0),
        (Cell::HW_VERSION, 0x0240),
        (Cell::I2C_ERRORS, 0x0058),
        (Cell::FILTER_ID_LO, 0x0400),
        (Cell::FILTER_ID_HI, 0x0404),
    ] {
        assert_eq!(address(cell), at, "{cell:?}");
    }
    for (level, at) in (0..6).zip((0x0200..).step_by(4)) {
        assert_eq!(address(Cell::level_speed(level)), at);
    }
    let words = COLA.into_iter().flat_map(|half| half.step_by(4));
    for (i, at) in words.enumerate() {
        assert_eq!(usize::from(address(Cell::cola(i))), at);
    }
    assert_eq!(Cell::mapping(Cell::COUNT), None);
}

#[test]
fn legacy_counters_and_settings_resolve_only_in_their_own_map() {
    let v17 = Layout::for_model(Model::Mb3).unwrap();
    for (counter, cell) in [
        (UsageCounter::ClimateBusOutages, Cell::I2C_ERRORS),
        (UsageCounter::RunningSeconds, Cell::USE_TIME),
        (UsageCounter::CleanedAir, Cell::PURIFY_VOLUME),
        (UsageCounter::AqiSum, Cell::AQI_SUM),
        (UsageCounter::AqiSamples, Cell::AQI_SAMPLES),
    ] {
        assert_eq!(v17.usage_counter(counter), Some(cell.index()));
        for model in [
            Model::Meb1.expect_buffered(),
            Model::Mb5.expect_buffered(),
            Model::Vb4.expect_buffered(),
            Model::Za1.expect_buffered(),
        ] {
            let other = Layout::for_model(model.model()).unwrap();
            assert_eq!(other.usage_counter(counter), None);
            assert_eq!(other.record_slot(Cell::FAVORITE_SPEED), None);
        }
    }
}
