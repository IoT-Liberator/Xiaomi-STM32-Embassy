//! Independent fixtures for board declarations and impossible requests.
use bus_config::{ClockTree::*, Oscillator::*, Pll, Uart, Watchdog, standard_timingr};

#[test]
fn crystal_and_internal_reference_generate_the_same_timer_domain() {
    for (sys, mul, div) in [(48, 96, 4), (56, 56, 2), (96, 96, 2)] {
        let c = Stm32f412.resolve(Crystal(16_000_000), sys * 1_000_000);
        assert_eq!(
            c.pll,
            Pll {
                prediv: 8,
                mul,
                div
            }
        );
        assert_eq!(c.apb1 * 2, c.sys);
        assert_eq!(c.apb2, c.sys);
        assert_eq!(c.timer, c.sys);
        assert_eq!(u32::from(c.prescaler(1_000_000)), sys - 1);
        assert_eq!(c.watchdog(3000), Watchdog { pr: 3, rlr: 2999 });
    }
    let hsi = Stm32f412.resolve(Internal, 72_000_000);
    assert_eq!(
        hsi.pll,
        Pll {
            prediv: 16,
            mul: 144,
            div: 2
        }
    );
}

#[test]
fn extended_pll_and_compatible_hal_both_reach_the_requested_rates() {
    for (source, sys, mul) in [
        (Crystal(16_000_000), 72, 9),
        (Internal, 72, 18),
        (Internal, 120, 30),
    ] {
        let c = Gd32f30x.resolve(source, sys * 1_000_000);
        assert_eq!(
            c.pll,
            Pll {
                prediv: 2,
                mul,
                div: 1
            }
        );
        assert_eq!(c.apb1 * 2, c.timer);
        assert_eq!(c.watchdog(3000), Watchdog { pr: 3, rlr: 3749 });
    }
}

#[test]
fn standard_mode_respects_the_entire_rise_time_allowance() {
    for mhz in (8..=48).step_by(4) {
        let c = Stm32f030.resolve(Internal, mhz * 1_000_000);
        let t = standard_timingr(c.sys);
        let scale = (t >> 28) + 1;
        let setup = ((t >> 20 & 15) + 1) * scale;
        let hold = (t >> 16 & 15) * scale;
        let high = ((t >> 8 & 255) + 1) * scale;
        let low = ((t & 255) + 1) * scale;
        assert!(setup * 1000 >= 1250 * mhz);
        assert!((hold + 3) * 1000 >= 250 * mhz);
        assert!((hold + 4) * 1000 <= 2190 * mhz);
        assert!((high + low + 4) * 1000 >= 10_000 * mhz);
        assert_eq!(c.systick(20) + 1, 20_000 * mhz);
        assert_eq!(c.watchdog(128), Watchdog { pr: 0, rlr: 1279 });
        assert_eq!(c.watchdog(200), Watchdog { pr: 0, rlr: 1999 });
    }
}

#[test]
fn uart_error_is_signed_and_does_not_depend_on_integer_baud_rounding() {
    let c = Uart::resolve(36_000_000, 115_200);
    assert_eq!((c.brr, c.actual_baud, c.error_ppm), (313, 115_016, -1597));
    assert_eq!(Uart::resolve(48_000_000, 9600).error_ppm, 0);
}

#[test]
#[should_panic(expected = "STM32F412 SYSCLK exceeds 100 MHz")]
fn processor_limit_identifies_the_resource() {
    let _ = Stm32f412.resolve(Crystal(16_000_000), 102_000_000);
}

#[test]
#[should_panic(expected = "STM32F030 PLLMUL")]
fn non_integral_f0_multiplier_is_rejected() {
    let _ = Stm32f030.resolve(Internal, 46_000_000);
}

#[test]
#[should_panic(expected = "Timer PSC")]
fn a_counter_rate_must_be_exact() {
    let _ = Stm32f412
        .resolve(Crystal(16_000_000), 48_000_000)
        .prescaler(7_000_000);
}

#[test]
#[should_panic(expected = "UART BRR")]
fn serial_clock_must_support_oversampling() {
    let _ = Uart::resolve(1_000_000, 115_200);
}

#[test]
fn pwm_preserves_the_carrier_and_an_independent_rtc_choice() {
    for (sys, psc, steps) in [(48, 7, 600), (56, 7, 700), (96, 14, 640)] {
        let c = Stm32f412.resolve(Crystal(16_000_000), sys * 1_000_000);
        let rtc = c.with_rtc();
        assert_eq!(rtc.pwm(10_000, 700), (psc, steps));
        assert_eq!(rtc.pwm(10_000, 700), c.pwm(10_000, 700));
        assert_eq!(rtc.watchdog(3000), c.watchdog(3000));
        assert_eq!(rtc.pll, c.pll);
        assert!(rtc.rtc_from_lsi && !c.rtc_from_lsi);
    }
}

#[test]
fn unused_f412_outputs_still_get_valid_dividers() {
    for sys in [24, 48, 56, 72, 96, 100] {
        let c = Stm32f412.resolve(Crystal(16_000_000), sys * 1_000_000);
        let (q, r) = c.f412_auxiliary_dividers();
        assert!((2..=15).contains(&q));
        assert!((2..=7).contains(&r));
        assert!(c.sys * c.pll.div <= 48_000_000 * u32::from(q));
    }
}
