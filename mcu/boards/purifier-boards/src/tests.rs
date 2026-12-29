//! Check the 3H calibration, motor limits and linker layout without the HAL.
use super::flash_map::*;
fn running() -> purifier_core::Settings {
    purifier_core::Settings {
        power: true,
        ..super::boot_settings()
    }
}
#[test]
fn slot_layout_matches_memory_map() {
    assert_eq!(SLOT_LAYOUT.slot_base, PRIMARY_SLOT.start);
    assert_eq!(SLOT_LAYOUT.vector_offset, APP_BASE - PRIMARY_SLOT.start);
    assert_eq!(SLOT_LAYOUT.max_len, PRIMARY_SLOT.len);
    assert_eq!(SLOT_LAYOUT.ram, 0x2000_0000..0x2004_0000);
    assert!(include_str!("../memory.x").contains("RAM : ORIGIN = 0x20000000, LENGTH = 256K - 16"));
}
#[test]
fn the_original_speeds_have_the_order_of_the_original_cycle() {
    assert!(super::STOCK_FAVORITE_HZ.windows(2).all(|w| w[0] <= w[1]));
    assert!(super::STOCK_MANUAL_HZ.windows(2).all(|w| w[0] < w[1]));
    // Manual levels 1 and 3 run at favorite levels 2 and 12; sleep at favorite level 0.
    assert_eq!(super::STOCK_MANUAL_HZ[0], super::STOCK_FAVORITE_HZ[2]);
    assert_eq!(super::STOCK_MANUAL_HZ[2], super::STOCK_FAVORITE_HZ[12]);
    assert_eq!(super::STOCK_SLEEP_HZ, super::STOCK_FAVORITE_HZ[0]);
}
#[test]
fn hardware_motor_params_validate_and_fit_the_stock_table() {
    let motor = purifier_core::MotorParams::new(super::motor_params()).unwrap();
    assert!(purifier_core::SpeedTable::new(super::speed_table(), motor).is_some());
    // The stall threshold covers the lowest stock speed.
    assert!(motor.stall_threshold_hz() <= super::STOCK_SLEEP_HZ);
    assert!(
        super::STOCK_FAVORITE_HZ
            .iter()
            .all(|&hz| hz <= motor.max_hz())
    );
}
#[test]
fn reference_clock_targets_follow_the_common_curve_without_a_host_write() {
    use purifier_core::curve::{CurveParams, command};
    let motor = purifier_core::MotorParams::new(super::motor_params()).unwrap();
    let table = purifier_core::SpeedTable::new(super::speed_table(), motor).unwrap();
    let ctl = purifier_core::Controller::new(running(), Some(table));
    let params = ctl.curve(purifier_core::CurveSet::Auto).params;
    assert_eq!(params, CurveParams::AUTO_DEFAULT);
    let x = params.shifted(ctl.anchor_x()).unwrap();
    let y = ctl.anchor_y().unwrap();
    assert_eq!(x, [0, 20, 35, 55, 100, 150]);
    assert_eq!(y, [97, 251, 340, 376, 430, 537]);
    for (pm, hz) in [
        (0, 97),
        (10, 174),
        (20, 251),
        (21, 257),
        (35, 340),
        (36, 342),
        (55, 376),
        (74, 399),
        (100, 430),
        (125, 484),
        (150, 537),
        (999, 537),
    ] {
        assert_eq!(command(x, y, params, pm * 10), hz, "pm={pm}");
    }
}

#[test]
fn stored_rpm_endpoints_scale_auto_before_clock_conversion() {
    use purifier_core::{Controller, CurveSet, Mode, Request, SpeedTable, profile::AirSample};
    let motor = purifier_core::MotorParams::new(super::motor_params()).unwrap();
    let load = |levels| SpeedTable::from_level_rpm(super::speed_table(), motor, levels);
    let mut ctl = Controller::new(running(), load([403, 773, 1300, 1539, 1851, 2127]));
    // Scaling 100..531 Hz instead would move the second anchor to 250 Hz.
    assert_eq!(ctl.anchor_y(), Some([100, 251, 339, 374, 426, 531]));
    assert_eq!(
        ctl.coarse_floor(AirSample {
            pm25: None,
            coarse: Some(33)
        }),
        1707
    );
    assert_eq!(
        ctl.curve_anchors(CurveSet::Sleep),
        Some([100, 193, 325, 384, 462, 531]),
    );
    ctl.apply(Request::SetMode(Mode::Manual)).unwrap();
    ctl.apply(Request::SetFanLevel(2)).unwrap();
    assert_eq!(ctl.fixed_demand().unwrap().whole_hz(), 384);
    ctl.set_table(load([403, 800, 1400, 1600, 1900, 2127]));
    assert_eq!(ctl.fixed_demand().unwrap().whole_hz(), 400);
    assert_eq!(ctl.anchor_y(), Some([100, 251, 339, 374, 426, 531]));
    ctl.set_table(load([400, 800, 1400, 1600, 1900, 2100]));
    assert_eq!(ctl.anchor_y(), Some([100, 248, 335, 369, 421, 525]));
    assert!(load([400, 800, 700, 1600, 1900, 2100]).is_none());
    ctl.set_table(load([300, 800, 1400, 1600, 1900, 2200]));
    assert_eq!(ctl.anchor_y(), Some([97, 255, 347, 384, 439, 550]));
    ctl.set_table(load([400; 6]));
    assert_eq!(ctl.anchor_y(), Some([100; 6]));
}

#[test]
fn the_indicator_threshold_does_not_move_the_motor_anchors() {
    let motor = purifier_core::MotorParams::new(super::motor_params()).unwrap();
    for good in 36..=114 {
        let mut raw = super::speed_table();
        raw.indicator_limits[1] = good;
        let table = purifier_core::SpeedTable::new(raw, motor).unwrap();
        let ctl = purifier_core::Controller::new(running(), Some(table));
        assert_eq!(ctl.anchor_x(), [0, 20, 35, 55, 100, 150]);
        assert_eq!(ctl.anchor_y(), Some([97, 251, 340, 376, 430, 537]));
    }
}
fn region(name: &str) -> (u32, &'static str) {
    let line = include_str!("../memory.x")
        .lines()
        .find(|l| l.trim_start().starts_with(name))
        .expect(name);
    let (_, rest) = line.split_once("ORIGIN = ").expect("origin");
    let (origin, length) = rest.split_once(", LENGTH = ").expect("length");
    (
        u32::from_str_radix(origin.trim_start_matches("0x"), 16).expect("hex"),
        length.trim(),
    )
}
#[test]
fn memory_map_matches() {
    let (origin, length) = region("EARLY");
    assert_eq!(origin, APP_BASE);
    assert_eq!(length.parse::<u32>().expect("bytes"), EARLY_VECTORS_LEN);
    let (origin, length) = region("FLASH");
    assert_eq!(origin, RUNTIME_BASE);
    let (kib, subtract) = length.split_once("K - ").expect("length expression");
    assert_eq!(
        kib.parse::<u32>().expect("KiB") * 1024 - subtract.parse::<u32>().expect("bytes"),
        PRIMARY_SLOT.end() - RUNTIME_BASE
    );
    let (origin, length) = region("RAM");
    assert_eq!(origin, RAM.start);
    assert_eq!(
        {
            let (k, n) = length.split_once("K - ").unwrap();
            k.parse::<u32>().unwrap() * 1024 - n.parse::<u32>().unwrap()
        },
        LINKED_RAM_LEN
    );
    assert_eq!(origin + LINKED_RAM_LEN, super::retained_state::RECORD_ADDR);
    assert_eq!(
        super::retained_state::RECORD_ADDR + super::retained_state::RECORD_RESERVED,
        RAM.end()
    );
}
