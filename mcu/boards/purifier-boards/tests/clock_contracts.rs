//! Independent route and timing checks for the peripheral adapters.
use bus_config::{I2cBus, SpiMode, SpiPads, SpiPort};
use purifier_profiles::{boards::*, devices::*};

#[test]
fn the_oscillators_feed_the_expected_domains() {
    for (board, mhz) in [
        (&AC_M6_B01, 56),
        (&MEB1_BOARD, 72),
        (&MB5_BOARD, 72),
        (&AC_M15_SC_B01, 72),
        (&ZA1_BOARD, 120),
    ] {
        let c = board.clocks;
        let sys = mhz * 1_000_000;
        assert_eq!((c.sys, c.apb1, c.apb2, c.timer), (sys, sys / 2, sys, sys));
        assert_eq!(c.timer / (u32::from(c.prescaler(1_000_000)) + 1), 1_000_000);
        let reload = purifier_core::deadline::Reload::for_clock(c.timer).unwrap();
        let ticks = |value| (u32::from(reload.psc) + 1) * (u32::from(value) + 1);
        assert_eq!(ticks(reload.arr), sys / 50);
        assert_eq!(ticks(reload.ccr), sys / 200);
    }
    assert_eq!(
        purifier_profiles::wire::product(purifier_profiles::Model::Mb3.expect_buffered())
            .motor
            .codec,
        purifier_core::fan::RpmTimer::WholeHz32 {
            timer_hz: AC_M6_B01.clocks.timer
        }
    );
}

#[test]
fn every_display_uses_the_fastest_compatible_divider() {
    for (board, hz, mode, edge) in [
        (&AC_M6_B01, 3_500_000, SpiMode::Mode0, 100),
        (&MEB1_BOARD, 4_500_000, SpiMode::Mode0, 100),
        (&MB5_BOARD, 4_500_000, SpiMode::Mode0, 56),
        (&AC_M15_SC_B01, 4_500_000, SpiMode::Mode0, 56),
        (&ZA1_BOARD, 7_500_000, SpiMode::Mode3, 56),
    ] {
        let port = board.buses.spi.unwrap();
        let spi = port.resolve(board.clocks);
        assert_eq!((spi.hz, port.device.mode), (hz, mode));
        assert!(spi.hz <= spi.limit_hz && spi.hz * 2 > spi.limit_hz);
        assert!(
            u64::from(spi.setup_cycles) * 1_000_000_000
                >= (edge + 20) * u64::from(board.clocks.sys)
        );
        assert!(
            u64::from(spi.hold_cycles) * 1_000_000_000 >= (edge + 15) * u64::from(board.clocks.sys)
        );
    }
}

#[test]
fn the_same_spi_peripheral_adapts_to_the_device_and_wiring() {
    let c = AC_M6_B01.clocks;
    let pads = AC_M6_B01.buses.spi.unwrap().pads;
    let fast = SpiPort::new(2, SSD1320, pads);
    let limited = SpiPort::new(
        2,
        SSD1320,
        SpiPads {
            max_hz: 2_000_000,
            ..pads
        },
    );
    assert_eq!(fast.resolve(c).hz, 14_000_000);
    assert_eq!(limited.resolve(c).hz, 1_750_000);
    assert_eq!(SSD1327.max_hz(), 4_545_454);
}

#[test]
fn the_whole_bus_obeys_the_slowest_participant_before_discovery() {
    let shared = I2cBus::fast(1, &[SHT4X, GAS_PROBE, RFID]);
    assert_eq!(shared.hz(), 100_000);
    assert_eq!(shared.limiter(), "gas probe");
    assert_eq!(I2cBus::fast(1, &[SHT4X, RFID]).hz(), 400_000);
    assert_eq!(I2cBus::standard(1, &[SHT4X, RFID]).hz(), 100_000);
    for (board, bus, timing) in [
        (&AC_M6_B01, 1, (28, 140, 29)),
        (&AC_M6_B01, 3, (28, 140, 29)),
        (&MEB1_BOARD, 1, (36, 0x801e, 11)),
        (&MEB1_BOARD, 3, (36, 180, 37)),
        (&MB5_BOARD, 1, (36, 180, 37)),
        (&AC_M15_SC_B01, 2, (36, 180, 37)),
        (&ZA1_BOARD, 1, (60, 300, 60)),
        (&ZA1_BOARD, 2, (60, 300, 60)),
    ] {
        assert_eq!(board.buses.i2c_port(bus).v1(board.clocks), timing);
    }
}

#[test]
fn each_wire_uses_its_own_clock_domain_and_peer_rate() {
    for (board, serial, brr) in [
        (&AC_M6_B01, 1, 486),
        (&AC_M6_B01, 6, 5833),
        (&MEB1_BOARD, 1, 625),
        (&MEB1_BOARD, 2, 3750),
        (&MB5_BOARD, 1, 625),
        (&MB5_BOARD, 4, 3750),
        (&AC_M15_SC_B01, 4, 313),
        (&AC_M15_SC_B01, 2, 3750),
        (&ZA1_BOARD, 2, 521),
        (&ZA1_BOARD, 4, 6250),
        (&ZA1_BOARD, 1, 12500),
        (&MB4_BOARD, 1, 417),
        (&MB4_BOARD, 2, 5000),
        (&MB4A_BOARD, 1, 417),
        (&MB4A_BOARD, 2, 5000),
        (&RMB1_BOARD, 2, 417),
        (&RMB1_BOARD, 1, 5000),
    ] {
        let timing = board.buses.uart_port(serial).resolve(board.clocks);
        assert_eq!(timing.brr, brr);
        assert!(timing.error_ppm.abs() <= 1600);
    }
}

#[test]
#[should_panic(expected = "SPI cannot satisfy device or board timing")]
fn impossible_serial_clock_has_a_bus_specific_diagnostic() {
    let mut port = AC_M6_B01.buses.spi.unwrap();
    port.pads.max_hz = 100_000;
    let _ = port.resolve(AC_M6_B01.clocks);
}

#[test]
#[should_panic(expected = "SPI GPIO rise/fall time exceeds device limit")]
fn even_a_slow_clock_needs_fast_enough_signal_edges() {
    let mut port = AC_M15_SC_B01.buses.spi.unwrap();
    port.pads.max_hz = 2_000_000;
    port.pads.signal_ns = 56;
    let _ = port.resolve(AC_M15_SC_B01.clocks);
}
