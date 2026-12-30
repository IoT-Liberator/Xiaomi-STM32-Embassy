//! Check the 3H calibration, motor limits and linker layout without the HAL.
use super::flash_map::*;
fn running() -> purifier_core::Settings {
    purifier_core::Settings {
        power: true,
        ..purifier_core::Settings::FACTORY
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
    let stock = purifier_profiles::MB3.speeds().unwrap();
    let favorites = stock.favorites();
    let manual = stock.manual_rpm.unwrap();
    assert!(favorites.is_sorted());
    assert!(manual.windows(2).all(|pair| pair[0] < pair[1]));
    assert_eq!(manual[0], favorites[2]);
    assert_eq!(manual[2], favorites[12]);
    assert_eq!(stock.sleep_rpm, favorites[0]);
    let limits = purifier_profiles::motor::MB3_LIMITS;
    assert!(limits.stall_threshold.get() <= stock.sleep_rpm);
    assert!(favorites.iter().all(|&rpm| rpm <= limits.maximum.get()));
}

#[test]
fn reference_targets_follow_the_common_curve_at_one_rpm_resolution() {
    use purifier_core::curve::{CurveParams, command};
    let ctl = purifier_core::Controller::new(running(), purifier_profiles::MB3.speeds());
    let params = ctl.curve(purifier_core::CurveSet::Auto).params;
    assert_eq!(params, CurveParams::AUTO_DEFAULT);
    let x = params.shifted(ctl.anchor_x()).unwrap();
    let y = ctl.anchor_y().unwrap();
    assert_eq!(x, [0, 20, 35, 55, 100, 150]);
    assert_eq!(y, [390, 1005, 1363, 1506, 1721, 2150]);
    for (pm, rpm) in [
        (0, 390),
        (5, 544),
        (10, 698),
        (15, 851),
        (20, 1005),
        (21, 1029),
        (35, 1363),
        (36, 1370),
        (55, 1506),
        (74, 1597),
        (100, 1721),
        (125, 1936),
        (150, 2150),
        (999, 2150),
    ] {
        assert_eq!(command(x, y, params, pm * 10), rpm, "pm={pm}");
    }
}

#[test]
fn stored_rpm_endpoints_scale_auto_without_quantizing_manual_or_sleep() {
    use purifier_core::{Controller, CurveSet, Mode, Request, profile::AirSample};
    use purifier_profiles::wire::MB3;
    let load = |levels| MB3.calibrated_speeds(levels);
    let mut ctl = Controller::new(running(), load([403, 773, 1300, 1539, 1851, 2127]));
    assert_eq!(ctl.anchor_y(), Some([403, 1006, 1356, 1496, 1707, 2127]));
    assert_eq!(
        ctl.coarse_floor(AirSample {
            pm25: None,
            coarse: Some(33)
        }),
        1707
    );
    ctl.set_curve(
        CurveSet::Sleep,
        1,
        purifier_core::CurveParams::SLEEP_DEFAULT,
    )
    .unwrap();
    assert_eq!(
        ctl.curve_anchors(CurveSet::Sleep),
        Some([403, 773, 1300, 1539, 1851, 2127]),
    );
    ctl.apply(Request::SetMode(Mode::Manual)).unwrap();
    ctl.apply(Request::SetFanLevel(2)).unwrap();
    assert_eq!(ctl.fixed_demand().unwrap().get(), 1539);
    ctl.set_table(load([403, 800, 1400, 1600, 1900, 2127]));
    assert_eq!(ctl.fixed_demand().unwrap().get(), 1600);
    assert_eq!(ctl.anchor_y(), Some([403, 1006, 1356, 1496, 1707, 2127]));
    ctl.set_table(load([400, 800, 1400, 1600, 1900, 2100]));
    assert_eq!(ctl.anchor_y(), Some([400, 994, 1340, 1478, 1685, 2100]));
    assert!(load([400, 800, 799, 1600, 1900, 2100]).is_none());
    ctl.set_table(load([300, 800, 1400, 1600, 1900, 2200]));
    assert_eq!(ctl.anchor_y(), Some([388, 1021, 1390, 1537, 1758, 2200]));
    ctl.set_table(load([403; 6]));
    assert_eq!(ctl.anchor_y(), Some([403; 6]));

    ctl.apply(Request::SetMode(Mode::Favorite)).unwrap();
    for (rpm, command) in [(300, 388), (1235, 1235), (2200, 2200)] {
        ctl.set_calibrated_favorite(MB3.bounded_favorite(rpm));
        assert_eq!(ctl.fixed_demand().unwrap().get(), command);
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
