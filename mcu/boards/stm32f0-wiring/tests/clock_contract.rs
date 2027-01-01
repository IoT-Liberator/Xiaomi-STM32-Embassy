//! Check the clock registers and time contracts at two legal STM32F030 rates.

use stm32f0_wiring::{
    Pin, UartPins, flash_access_register, independent_watchdog, internal_clock, pll_register,
    standard_i2c_timing, uart_timing,
};

#[test]
fn one_clock_change_derives_each_peripheral_without_moving_time_contracts() {
    const RADIO: UartPins = UartPins {
        instance: 1,
        tx: Pin::Pa(9),
        rx: Pin::Pa(10),
        alternate_function: 1,
        baud: 115_200,
    };
    const PARTICLES: UartPins = UartPins {
        instance: 2,
        tx: Pin::Pa(2),
        rx: Pin::Pa(3),
        alternate_function: 1,
        baud: 9_600,
    };
    for (sys, rcc, acr, radio_brr, particle_brr, i2c_word) in [
        (24_000_000, 4 << 18, 0x10, 208, 2500, 0x10e2_3a3a),
        (48_000_000, 10 << 18, 0x11, 417, 5000, 0x30e3_3a3b),
    ] {
        let clocks = internal_clock(sys);
        assert_eq!(pll_register(clocks), rcc);
        assert_eq!(flash_access_register(clocks), acr);
        assert_eq!(uart_timing(clocks, RADIO).brr, radio_brr);
        assert_eq!(uart_timing(clocks, PARTICLES).brr, particle_brr);
        // TIMINGR for the selected kernel rates, at the same Standard-mode
        // edge and filter allowances on the two buses.
        assert_eq!(standard_i2c_timing(clocks, 1), i2c_word);
        assert_eq!(standard_i2c_timing(clocks, 2), i2c_word);
        assert_eq!((u32::from(clocks.prescaler(1_000)) + 1) * 1_000, sys);
        assert_eq!(
            (u32::from(clocks.prescaler(1_000_000)) + 1) * 1_000_000,
            sys
        );
        assert_eq!((clocks.systick(20) + 1) * 50, sys);
        assert_eq!(clocks.cycles_for_ns(5_000) * 200_000, sys);
        let watchdog = independent_watchdog(200);
        assert_eq!(watchdog, clocks.watchdog(200));
        assert_eq!((watchdog.rlr + 1) * (4 << watchdog.pr), 8_000);
    }
}

#[test]
#[should_panic(expected = "STM32F030 SYSCLK exceeds 48 MHz")]
fn rejects_a_clock_above_the_processor_limit() {
    internal_clock(96_000_000);
}
