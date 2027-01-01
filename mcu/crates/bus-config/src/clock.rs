//! Clock domains used by the supported processors. The HAL programs RCC
//! and checks its own limits. Boards using an extended PLL supply the fields
//! directly to their clock adapter. All outputs have integral MHz values.

/// The clock tree selected by the processor declaration.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ClockTree {
    /// RM0402, PLLM/N/P and a divided APB1.
    Stm32f412,
    /// GD32F30x manual, RCU_CFG0 with the extended PLLMF field.
    Gd32f30x,
    /// RM0360, HSI/2 fed to PLLMUL.
    Stm32f030,
}

/// Input selected on the board. The internal oscillator rate comes from silicon.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Oscillator {
    /// On-chip high-speed RC oscillator.
    Internal,
    /// Frequency of the external crystal in Hz.
    Crystal(u32),
}

/// The output is input / prediv × mul / div.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Pll {
    /// Reference divider before multiplication.
    pub prediv: u32,
    /// Frequency multiplier.
    pub mul: u32,
    /// Output divider.
    pub div: u32,
}

/// The APB1 timer kernel runs at twice the peripheral rate when divided.
/// Both timer domains consequently run at SYSCLK.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Clocks {
    /// Oscillator selection.
    pub oscillator: Oscillator,
    /// Realizable PLL settings.
    pub pll: Pll,
    /// Core, AHB and SysTick source.
    pub sys: u32,
    /// Low-speed bus.
    pub apb1: u32,
    /// High-speed bus.
    pub apb2: u32,
    /// Timer kernel.
    pub timer: u32,
    /// Nominal independent watchdog oscillator. Its tolerance is physical.
    pub low_speed: u32,
    /// Route the low-speed RC oscillator to the real-time clock.
    pub rtc_from_lsi: bool,
}

const MHZ: u32 = 1_000_000;

impl ClockTree {
    /// Nominal rate of the independent low-speed watchdog oscillator.
    pub const fn low_speed(self) -> u32 {
        match self {
            Self::Stm32f412 => 32_000,
            Self::Gd32f30x | Self::Stm32f030 => 40_000,
        }
    }

    /// Solve for an exact system rate within the supported peripheral plan.
    /// F4 and GD32 keep APB1 divided by two even below the bus ceiling.
    /// This keeps the timer kernel undivided with the same RCC topology.
    #[must_use]
    pub const fn resolve(self, oscillator: Oscillator, sys: u32) -> Clocks {
        assert!(
            sys != 0 && sys.is_multiple_of(MHZ),
            "SYSCLK must supply an exact 1 MHz timer"
        );
        let (pll, apb1) = match self {
            Self::Stm32f412 => {
                assert!(sys >= 24 * MHZ, "STM32F412 PLL output below 24 MHz");
                assert!(sys <= 100 * MHZ, "STM32F412 SYSCLK exceeds 100 MHz");
                (f412_pll(oscillator, sys), sys / 2)
            }
            Self::Gd32f30x => {
                assert!(sys <= 120 * MHZ, "GD32F30x SYSCLK exceeds 120 MHz");
                (gd32_pll(oscillator, sys), sys / 2)
            }
            Self::Stm32f030 => {
                assert!(
                    matches!(oscillator, Oscillator::Internal),
                    "STM32F030 requires the HSI/2 clock path"
                );
                assert!(sys <= 48 * MHZ, "STM32F030 SYSCLK exceeds 48 MHz");
                let input = 8 * MHZ / 2;
                assert!(
                    sys.is_multiple_of(input) && sys / input >= 2,
                    "STM32F030 PLLMUL needs an integer multiple of HSI/2, at least two"
                );
                (
                    Pll {
                        prediv: 2,
                        mul: sys / input,
                        div: 1,
                    },
                    sys,
                )
            }
        };
        assert!(
            apb1.is_multiple_of(MHZ),
            "I2C FREQ needs an integral APB1 frequency in MHz"
        );
        Clocks {
            oscillator,
            pll,
            sys,
            apb1,
            apb2: sys,
            timer: sys,
            low_speed: self.low_speed(),
            rtc_from_lsi: false,
        }
    }
}

// RM0402. Prefer a 2 MHz crystal reference and the smallest output
// divider that puts VCO in range. HSI uses a 1 MHz reference.
const fn f412_pll(oscillator: Oscillator, sys: u32) -> Pll {
    let source = match oscillator {
        Oscillator::Crystal(hz) => {
            assert!(
                hz >= 4 * MHZ && hz <= 26 * MHZ,
                "STM32F412 HSE crystal must be 4..26 MHz"
            );
            hz
        }
        Oscillator::Internal => 16 * MHZ,
    };
    let mut div = 2;
    while div <= 8 {
        let vco = sys * div;
        if vco >= 100 * MHZ && vco <= 432 * MHZ {
            let mut prediv = match oscillator {
                Oscillator::Internal => source / MHZ,
                Oscillator::Crystal(_) => source.div_ceil(2 * MHZ),
            };
            while prediv <= source / MHZ && prediv <= 63 {
                let input = source / prediv;
                if source.is_multiple_of(prediv) && vco.is_multiple_of(input) {
                    let mul = vco / input;
                    if mul >= 50 && mul <= 432 {
                        return Pll { prediv, mul, div };
                    }
                }
                prediv += 1;
            }
        }
        div += 2;
    }
    panic!("STM32F412 PLLM/N/P cannot synthesize SYSCLK within the VCO limits")
}

const fn gd32_pll(oscillator: Oscillator, sys: u32) -> Pll {
    let source = match oscillator {
        Oscillator::Internal => 8 * MHZ,
        Oscillator::Crystal(hz) => {
            // The crystal path is configured through the F103 HAL.
            assert!(
                hz >= 4 * MHZ && hz <= 16 * MHZ,
                "GD32 HXTAL outside the 4..16 MHz HAL range"
            );
            assert!(
                sys <= 72 * MHZ,
                "GD32 HXTAL exceeds 72 MHz F103 HAL clock support"
            );
            hz
        }
    };
    let input = source / 2;
    assert!(
        source.is_multiple_of(2) && sys.is_multiple_of(input),
        "GD32 PLLMF needs an exact multiple of the divided source"
    );
    let mul = sys / input;
    assert!(
        mul >= 2 && mul <= 32,
        "GD32 PLLMF outside the supported multiplier range"
    );
    if matches!(oscillator, Oscillator::Crystal(_)) {
        assert!(
            mul <= 16,
            "GD32 HXTAL multiplier outside the F103 HAL range"
        );
    }
    Pll {
        prediv: 2,
        mul,
        div: 1,
    }
}

/// Independent watchdog registers. The timeout covers RLR + 1 ticks.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Watchdog {
    /// Prescaler encoding, divide by 4 × 2^PR.
    pub pr: u32,
    /// Zero-based reload, 12 bits.
    pub rlr: u32,
}

impl Watchdog {
    /// Choose the highest-resolution watchdog setting that fits the request.
    pub const fn resolve(low_speed: u32, ms: u32) -> Self {
        let ticks = low_speed as u64 * ms as u64;
        let mut pr = 0;
        while pr <= 6 {
            let count = ticks.div_ceil(4000 << pr);
            if count > 0 && count <= 4096 {
                return Self {
                    pr,
                    rlr: count as u32 - 1,
                };
            }
            pr += 1;
        }
        panic!("IWDG timeout cannot fit a 12-bit reload and prescaler")
    }
}

impl Clocks {
    /// Enable RTC from the independent low-speed domain.
    #[must_use]
    pub const fn with_rtc(self) -> Self {
        Self {
            rtc_from_lsi: true,
            ..self
        }
    }

    /// RM0402 RCC_PLLCFGR. Keep unused Q and R outputs in their legal
    /// divider ranges. Q is at most 48 MHz. A USB consumer would require
    /// exactly 48 MHz. R is limited to the main clock output rating.
    pub const fn f412_auxiliary_dividers(self) -> (u8, u8) {
        let vco = self.sys * self.pll.div;
        let q = vco.div_ceil(48 * MHZ);
        let r = vco.div_ceil(100 * MHZ);
        (q as u8, if r < 2 { 2 } else { r as u8 })
    }

    /// Exact timer prescaler, with no truncation of the counter rate.
    pub const fn prescaler(self, hz: u32) -> u16 {
        assert!(
            hz > 0 && self.timer.is_multiple_of(hz),
            "Timer PSC cannot produce the requested counter rate"
        );
        let divisor = self.timer / hz;
        assert!(divisor <= 65_536, "Timer PSC exceeds 16 bits");
        (divisor - 1) as u16
    }

    /// Highest duty resolution up to the panel's nominal number of steps,
    /// with an exact PWM carrier. Returns the prescaler and steps per cycle.
    pub const fn pwm(self, hz: u32, steps: u32) -> (u16, u32) {
        match pwm_period(self.timer, hz, steps, false) {
            Some(period) => period,
            None => panic!("PWM prescaler cannot supply the requested carrier and duty resolution"),
        }
    }

    /// Down-counter reload for a deadline in core-clocked SysTick ticks.
    pub const fn systick(self, ms: u32) -> u32 {
        let ticks = self.sys as u64 / 1000 * ms as u64;
        assert!(
            ticks > 0 && ticks <= 1 << 24,
            "SysTick deadline exceeds its 24-bit counter"
        );
        (ticks - 1) as u32
    }

    /// Choose the highest-resolution watchdog setting that fits the request.
    pub const fn watchdog(self, ms: u32) -> Watchdog {
        Watchdog::resolve(self.low_speed, ms)
    }

    /// Round a minimum GPIO hold interval up to whole core cycles.
    pub const fn cycles_for_ns(self, ns: u32) -> u32 {
        (self.sys as u64 * ns as u64).div_ceil(1_000_000_000) as u32
    }
}

/// Find a 16-bit compatible PWM period as `(PSC, ARR + 1)`.
///
/// The carrier is exact. With `exact_steps` set, the duty resolution must
/// equal `steps`. Otherwise it may decrease to fit the timer clock.
pub const fn pwm_period(
    timer_hz: u32,
    carrier_hz: u32,
    steps: u32,
    exact_steps: bool,
) -> Option<(u16, u32)> {
    if timer_hz == 0
        || carrier_hz == 0
        || !timer_hz.is_multiple_of(carrier_hz)
        || steps < 2
        || steps > 65_536
    {
        return None;
    }
    let period = timer_hz / carrier_hz;
    let mut divisor = period.div_ceil(steps);
    if exact_steps {
        return if period.is_multiple_of(steps) && divisor <= 65_536 {
            Some(((divisor - 1) as u16, steps))
        } else {
            None
        };
    }
    while divisor <= 65_536 && divisor <= period / 2 {
        if period.is_multiple_of(divisor) {
            return Some(((divisor - 1) as u16, period / divisor));
        }
        divisor += 1;
    }
    None
}
