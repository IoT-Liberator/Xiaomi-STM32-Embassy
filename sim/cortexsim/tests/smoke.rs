//! The first second of the 3H: vector table, clocks, start-up pin levels and the greeting in
//! the log.

mod harness;
use harness::{image::slot_without_host, sim::MiioLink};

#[test]
fn the_firmware_starts_from_the_primary_slot() {
    let mut s = slot_without_host();
    assert_eq!(
        s.read32(0xE000_ED08),
        0x0800_C200,
        "the simulator must start from the slot's vector table"
    );
    s.run(100);
    assert_eq!(
        s.read32(0xE000_ED08),
        0x0800_C400,
        "the run-time vector table was not selected"
    );
    // The flash model starts erased, as the part does (CortexSim's docs/SCENARIO_TIMING.md).
    assert_eq!(
        s.read32(0x0800_0000),
        0xFFFF_FFFF,
        "the image wrote into the loader sectors"
    );
}

#[test]
fn the_core_runs_from_the_expected_pll() {
    let mut s = slot_without_host();
    s.run(100);
    let cfgr = s.read32(0x4002_3808);
    assert_eq!((cfgr >> 2) & 3, 2, "system clock is not the PLL");
    assert_eq!((cfgr >> 4) & 0xF, 0, "AHB is divided");
    assert_eq!((cfgr >> 10) & 7, 4, "APB1 is not divided by 2");
    assert_eq!((cfgr >> 13) & 7, 0, "APB2 is divided");
    let pll = s.read32(0x4002_3804);
    assert_eq!(
        pll & 0x7F43_7FFF,
        firmware_scenarios::clock_trial::selected().pll,
        "PLL factors or source differ"
    );
}

#[test]
fn lines_without_a_driver_have_the_stock_start_up_levels() {
    let mut s = slot_without_host();
    s.run(100);
    for (port, pin, level) in [
        (0x4002_0000u32, 15, 1),
        (0x4002_0800, 10, 1),
        (0x4002_0400, 8, 0),
        (0x4002_0400, 9, 1),
    ] {
        let moder = s.read32(port);
        let odr = s.read32(port + 0x14);
        assert_eq!(
            (moder >> (2 * pin)) & 3,
            1,
            "{port:#x} pin {pin} is not an output"
        );
        assert_eq!(
            (odr >> pin) & 1,
            level,
            "{port:#x} pin {pin} has the wrong level"
        );
    }
}

#[test]
fn the_log_identifies_the_running_firmware() {
    let mut s = slot_without_host();
    s.run(1200);
    assert!(
        s.log_contains("purifier hello"),
        "no greeting: {:?}",
        s.log()
    );
    assert!(
        s.log_contains("miio ext 1"),
        "no service version: {:?}",
        s.log()
    );
}

/// Run independently opened copies of the same application. Compare the
/// timestamped UART and pin trace, not just the final MIIO values.
#[test]
fn boot_and_poll_has_a_repeatable_pin_and_uart_trace() {
    fn run() -> (firmware_scenarios::assembly::Trace, Vec<String>) {
        let mut s = harness::image::slot_with_host();
        s.run(5000);
        let host = &s.b.host;
        assert_eq!(
            host.first("model ").map(|line| line.1.as_str()),
            Some("model zhimi.airpurifier.mb3"),
        );
        assert!(host.first("mcu_version ").is_some());
        assert!(host.first("get_down").expect("no get_down poll").0 <= 4000);
        assert!(host.polls >= 5, "only {} polls answered", host.polls);
        // The current image exports the diagnostic greeting through RTT.
        assert!(s.log_contains("purifier hello"), "no RTT startup greeting");
        (s.b.trace, s.log())
    }
    assert_eq!(run(), run(), "two identical boots diverged");
}
