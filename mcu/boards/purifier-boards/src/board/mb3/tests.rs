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
    assert!(
        include_str!("../../../memory.x").contains("RAM : ORIGIN = 0x20000000, LENGTH = 256K - 16")
    );
}
#[test]
fn stock_speeds_are_ordered_like_the_stock_cycle() {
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
fn stock_table_validates_and_bands_follow_the_stock_limits() {
    let motor = purifier_core::MotorParams::new(super::motor_params()).unwrap();
    let table = purifier_core::SpeedTable::new(super::speed_table(), motor).unwrap();
    let settings = running();
    let mut ctl = purifier_core::Controller::new(settings, Some(table));
    let cases = [
        (None, 97),
        (Some(0), 97),
        (Some(20), 97),
        (Some(21), 165),
        (Some(35), 165),
        (Some(36), 165),
        (Some(43), 192),
        (Some(67), 192),
        (Some(68), 165),
        (Some(76), 192),
        (Some(83), 325),
        (Some(107), 325),
        (Some(123), 400),
        (Some(142), 400),
        (Some(158), 475),
        (Some(242), 475),
        (Some(258), 537),
        (Some(999), 537),
    ];
    for (pm, hz) in cases {
        let mut fresh = purifier_core::Controller::new(settings, Some(table));
        assert_eq!(fresh.demand_hz(0, pm), hz, "pm {pm:?}");
    }
    assert_eq!(ctl.demand_hz(0, Some(258)), 537);
}

/// PM2.5 before and after, with the speed before and after on the original. In the
/// marked places the original keeps the speed it had, and ours is the second value.
#[test]
fn auto_ends_a_change_one_step_early_near_a_limit() {
    let motor = purifier_core::MotorParams::new(super::motor_params()).unwrap();
    let table = purifier_core::SpeedTable::new(super::speed_table(), motor).unwrap();
    let same = |hz: u16| (hz, hz);
    let air = [
        6, 15, 24, 31, 35, 40, 45, 72, 78, 92, 112, 117, 135, 147, 153, 198, 245, 252, 304,
    ];
    for (from, before, after) in [
        (
            6,
            97,
            [
                same(97),
                same(97),
                same(165),
                same(165),
                same(165),
                (97, 165),
                same(192),
                (97, 165),
                same(192),
                same(325),
                same(192),
                same(325),
                same(400),
                same(325),
                same(400),
                same(475),
                same(400),
                same(475),
                same(537),
            ],
        ),
        (
            30,
            165,
            [
                same(97),
                same(165),
                same(165),
                same(165),
                same(165),
                same(165),
                same(192),
                same(165),
                same(192),
                same(325),
                same(192),
                same(325),
                same(400),
                same(325),
                same(400),
                same(475),
                same(400),
                same(475),
                same(537),
            ],
        ),
        (
            50,
            192,
            [
                same(97),
                (192, 165),
                same(165),
                same(165),
                same(165),
                same(192),
                same(192),
                same(192),
                same(192),
                same(325),
                same(192),
                same(325),
                same(400),
                same(325),
                same(400),
                same(475),
                same(400),
                same(475),
                same(537),
            ],
        ),
        (
            92,
            325,
            [
                same(97),
                (325, 165),
                same(165),
                same(165),
                same(165),
                same(325),
                same(192),
                same(325),
                same(325),
                same(325),
                same(325),
                same(325),
                same(400),
                same(325),
                same(400),
                same(475),
                same(400),
                same(475),
                same(537),
            ],
        ),
        (
            135,
            400,
            [
                same(97),
                (400, 165),
                same(165),
                same(165),
                same(165),
                same(325),
                same(192),
                same(325),
                same(400),
                same(325),
                same(400),
                same(400),
                same(400),
                same(400),
                same(400),
                same(475),
                same(400),
                same(475),
                same(537),
            ],
        ),
        (
            198,
            475,
            [
                same(97),
                (475, 165),
                same(165),
                same(165),
                same(165),
                same(325),
                same(192),
                same(325),
                same(400),
                same(325),
                same(400),
                same(475),
                same(400),
                same(475),
                same(475),
                same(475),
                same(475),
                same(475),
                same(537),
            ],
        ),
        (
            304,
            537,
            [
                same(97),
                (537, 165),
                same(165),
                same(165),
                same(165),
                same(325),
                same(192),
                same(325),
                same(400),
                same(325),
                same(400),
                same(475),
                same(400),
                same(475),
                same(537),
                same(475),
                same(537),
                same(537),
                same(537),
            ],
        ),
    ] {
        for (pm, (_original, ours)) in air.into_iter().zip(after) {
            let mut ctl = purifier_core::Controller::new(running(), Some(table));
            assert_eq!(ctl.demand_hz(0, Some(from)), before);
            // It looks again after ten seconds.
            assert_eq!(ctl.demand_hz(9_999, Some(pm)), before);
            assert_eq!(ctl.demand_hz(10_000, Some(pm)), ours, "{from} to {pm}");
        }
    }
    // Between 11 and 20 the fan does not hunt: up from the lowest speed only above,
    // and down from the next only below.
    for (from, hz) in [(6, 97), (30, 165)] {
        let mut ctl = purifier_core::Controller::new(running(), Some(table));
        for (now, pm) in [(0, from), (20_000, 11), (40_000, 20), (60_000, 15)] {
            assert_eq!(ctl.demand_hz(now, Some(pm)), hz);
        }
    }
}
fn region(name: &str) -> (u32, &'static str) {
    let line = include_str!("../../../memory.x")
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
    assert_eq!(origin + LINKED_RAM_LEN, super::boot_attempt::RECORD_ADDR);
    assert_eq!(
        super::boot_attempt::RECORD_ADDR + super::boot_attempt::RECORD_RESERVED,
        RAM.end()
    );
}
