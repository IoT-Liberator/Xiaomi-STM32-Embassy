//! Check the clock registers and time contracts at two legal STM32F030 rates.

use stm32f0_wiring::{
    Pin, UartPins, flash_access_register, independent_watchdog, internal_clock, pll_register,
    standard_i2c_timing, uart_timing,
};

#[test]
fn schematic_routes_preserve_the_selected_gpio_and_fixed_mux() {
    use stm32f0_wiring::I2cPinMux;
    for (token, pin) in [
        ("PA9", Pin::Pa(9)),
        ("PB10", Pin::Pb(10)),
        ("PC13", Pin::Pc(13)),
        ("PF7", Pin::Pf(7)),
    ] {
        assert_eq!(Pin::named(token), pin);
    }
    assert_eq!(
        I2cPinMux::resolve(2, Pin::Pf(6), Pin::Pf(7)),
        I2cPinMux::Fixed
    );
    assert_eq!(
        I2cPinMux::resolve(2, Pin::Pb(10), Pin::Pb(11)),
        I2cPinMux::Alternate(1)
    );
}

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

#[test]
fn routed_i2c_uses_the_selected_peripherals_clock_and_gate() {
    use stm32f0_wiring::{I2cPinMux, I2cSetup};

    let clocks = internal_clock(48_000_000);
    let eeprom = I2cSetup::resolve(clocks, 1, Pin::Pb(8), Pin::Pb(9), I2cPinMux::Alternate(1));
    let climate = I2cSetup::resolve(clocks, 2, Pin::Pf(6), Pin::Pf(7), I2cPinMux::Fixed);
    assert_eq!(
        (eeprom.base, eeprom.enable, eeprom.select_sysclk),
        (0x4000_5400, 1 << 21, true)
    );
    assert_eq!(
        (climate.base, climate.enable, climate.select_sysclk),
        (0x4000_5800, 1 << 22, false)
    );
    assert_eq!(eeprom.pin_mux, I2cPinMux::Alternate(1));
    assert_eq!(climate.pin_mux, I2cPinMux::Fixed);
    assert_eq!(eeprom.timing, 0x30e3_3a3b);
    assert_eq!(climate.timing, 0x30e3_3a3b);
}

#[test]
#[should_panic(expected = "fixed STM32F030 route requires I2C2 on PF6/PF7")]
fn rejects_fixed_pin_routing_on_i2c1() {
    use stm32f0_wiring::{I2cPinMux, I2cSetup};

    I2cSetup::resolve(
        internal_clock(48_000_000),
        1,
        Pin::Pf(6),
        Pin::Pf(7),
        I2cPinMux::Fixed,
    );
}

#[test]
#[should_panic(expected = "USART TX/RX pins do not match the selected controller and mux")]
fn crossing_tx_and_rx_is_not_a_legal_route() {
    uart_timing(
        internal_clock(48_000_000),
        UartPins {
            instance: 1,
            tx: Pin::Pb(7),
            rx: Pin::Pb(6),
            alternate_function: 0,
            baud: 115_200,
        },
    );
}

#[test]
#[should_panic(expected = "USART TX/RX pins do not match the selected controller and mux")]
fn rejects_an_alternate_function_belonging_to_a_different_pad() {
    uart_timing(
        internal_clock(48_000_000),
        UartPins {
            instance: 1,
            tx: Pin::Pb(6),
            rx: Pin::Pb(7),
            alternate_function: 1,
            baud: 115_200,
        },
    );
}

#[test]
#[should_panic(expected = "I2C pins do not match the selected controller and mux")]
fn a_valid_pin_pair_cannot_move_to_an_unconnected_controller() {
    use stm32f0_wiring::{I2cPinMux, I2cSetup};
    I2cSetup::resolve(
        internal_clock(48_000_000),
        1,
        Pin::Pb(10),
        Pin::Pb(11),
        I2cPinMux::Alternate(1),
    );
}
