//! One declaration supplies HAL ownership, direct register access and EXTI masks.
//! Channel numbers in the maps are one-based as in the peripheral manual.
//! The board reads bus instances from the same routing declaration. The HAL
//! checks pin routing when `purifier-boards/src/init.rs` consumes Pins.
macro_rules! exti_mask {
    () => {
        0
    };
    (EXTI0) => {
        1 << 0
    };
    (EXTI2) => {
        1 << 2
    };
    (EXTI4) => {
        1 << 4
    };
    (EXTI5) => {
        1 << 5
    };
    (EXTI7) => {
        1 << 7
    };
    (EXTI9) => {
        1 << 9
    };
    (EXTI10) => {
        1 << 10
    };
}
pub(super) use exti_mask;

// Early faults can precede timer initialization. Only touch a clocked timer.
macro_rules! enabled {
    (TIM2) => {
        pac::RCC.apb1enr().read().tim2en()
    };
    (TIM3) => {
        pac::RCC.apb1enr().read().tim3en()
    };
    (TIM4) => {
        pac::RCC.apb1enr().read().tim4en()
    };
    (TIM5) => {
        pac::RCC.apb1enr().read().tim5en()
    };
}
pub(super) use enabled;

// Use the same one-based channel for the HAL pin and the PAC register index.
macro_rules! fan_route {
    (2) => {
        pub(crate) fn fan_channels<T, U>(pin: T) -> (Option<T>, Option<U>) {
            (Some(pin), None)
        }
    };
    (3) => {
        pub(crate) fn fan_channels<T, U>(pin: U) -> (Option<T>, Option<U>) {
            (None, Some(pin))
        }
    };
}
pub(super) use fan_route;

// The PAC uses a different debug register on each processor family;
// the selected timer determines which freeze bit to set in that register.
macro_rules! freeze_timer {
    ($w:ident, TIM2) => {
        $w.set_tim2(true)
    };
    ($w:ident, TIM3) => {
        $w.set_tim3(true)
    };
    ($w:ident, TIM4) => {
        $w.set_tim4(true)
    };
    ($w:ident, TIM5) => {
        $w.set_tim5(true)
    };
}
pub(super) use freeze_timer;

// Compare the numeric bus declaration with the HAL/PAC instance supplied by the
// wiring. STM32 names these peripherals SPI1 through SPI6.
pub(super) const fn display_bus_matches(controller: &str, instance: u8) -> bool {
    match controller.as_bytes() {
        [b'S', b'P', b'I', number @ b'1'..=b'6'] => *number - b'0' == instance,
        _ => false,
    }
}

const _: () = {
    assert!(display_bus_matches("SPI1", 1));
    assert!(display_bus_matches("SPI2", 2));
    assert!(!display_bus_matches("SPI1", 2));
};

// A labelled reserved pad is consumed here, and the same declaration
// exposes the role to host tools without another wiring table.
macro_rules! reserved_pads {
    ($p:ident, ()) => { () };
    ($p:ident, [$($(@ $role:ident : $pad:ident =>)? $init:expr),* $(,)?]) => {
        [$({ $(let $role = $p.$pad;)? $init }),*]
    };
}
pub(crate) use reserved_pads;

macro_rules! pinout {
    (
     fan: $timer:ident, $pwm:ident, $channel:tt, $trigger:ident,
     miio: $uart:ident, particles: $pm:ident, $(gestures: $gestures:ident,)?
     display: $spi:ident, $dma:ident, $dma_irq:ident,
     i2c {
         $($bus:ident: $controller:ident
             ($scl:ident: $scl_pin:ident, $sda:ident: $sda_pin:ident)
             $mode:ident [$($device:ident at $address:literal),+ $(,)?]),+ $(,)?
     }
     hal {
         buzzer: $tone_timer:ident, $tone_pin:ident, $tone_channel:literal,
         reserve($p:ident, $tone:ident) $reserved:tt,
         key_line: $key_line:ident,
         edges { tach: $tach:ident, contact: $contact:ident, key: $key:ident $(, lid: $lid:ident)? }
         deadline: $deadline:ident, timebase: $timebase:ident,
         motor_executor: $executor:ident, motor_tick: $tick:ident, $(touch_irq: $touch_irq:ident,)?
         pins { $($name:ident: $pin:ident),+ $(,)? }
     }
    ) => {
        use embassy_stm32::{Peri, interrupt, pac, peripherals};
        use embassy_stm32::interrupt::{Priority, typelevel::Interrupt as _};

        pub(crate) const KEY_LINE: crate::KeyLine = crate::KeyLine::$key_line;
        pub(crate) const KEY_EDGE: embassy_stm32::exti::TriggerEdge = if KEY_LINE.asserted(true) {
            embassy_stm32::exti::TriggerEdge::Rising
        } else {
            embassy_stm32::exti::TriggerEdge::Falling
        };

        embassy_stm32::bind_interrupts!(pub(crate) struct UartIrqs {
            $uart => embassy_stm32::usart::BufferedInterruptHandler<peripherals::$uart>;
            $pm => embassy_stm32::usart::BufferedInterruptHandler<peripherals::$pm>;
            $($gestures => embassy_stm32::usart::BufferedInterruptHandler<peripherals::$gestures>;)?
        });

        embassy_stm32::bind_interrupts!(pub(crate) struct DisplayIrq {
            $dma_irq => embassy_stm32::dma::InterruptHandler<peripherals::$dma>;
        });

        const _: () = assert!(
            super::pinout::display_bus_matches(
                stringify!($spi),
                crate::clocks::timing::DISPLAY.instance,
            ),
            "OLED bus declaration disagrees with the SPI peripheral in the board wiring",
        );

        pub(crate) use interrupt::$deadline as DEADLINE_IRQ;
        pub(crate) use interrupt::$executor as EXECUTOR_IRQ;
        pub(crate) use interrupt::$tick as MOTOR_TICK_IRQ;
        pub(crate) use pac::$deadline as DEADLINE_TIMER;
        pub(crate) use pac::$spi as DISPLAY_SPI;
        pub(crate) use peripherals::$spi as DisplaySpi;
        pub(crate) use peripherals::$deadline as DeadlineTimer;
        #[cfg(update_receiver = "application")]
        pub(crate) use pac::{$timebase as TIMEBASE, $uart as RADIO_UART};

        pub(crate) fn prioritize_motor_interrupts() {
            use interrupt::typelevel as irq;
            irq::$deadline::set_priority(crate::drivers::critical::UNMASKED);
            irq::$uart::set_priority(Priority::P7);
            irq::$pm::set_priority(Priority::P7);
            $(irq::$gestures::set_priority(Priority::P7);)?
            $(irq::$touch_irq::set_priority(Priority::P7);)?
            irq::$tick::set_priority(Priority::P5);
            irq::$executor::set_priority(Priority::P6);
        }

        #[interrupt]
        fn $deadline() {
            crate::drivers::deadline::on_deadline_interrupt();
        }

        #[interrupt]
        fn $tick() {
            crate::drivers::deadline::TICK.signal(());
        }

        #[interrupt]
        fn $executor() {
            crate::drivers::deadline::dispatch_motor();
        }

        pub(crate) fn freeze_supervisor_timers_on_halt() {
            #[cfg(stm32f4)]
            let freeze = pac::DBGMCU.apb1fzr();
            #[cfg(not(stm32f4))]
            let freeze = pac::DBGMCU.cr();
            freeze.modify(|w| {
                super::pinout::freeze_timer!(w, $timebase);
                super::pinout::freeze_timer!(w, $deadline);
                w.set_iwdg(true);
            });
        }


        use super::pinout::exti_mask;
        pub(crate) const LINES: crate::drivers::contacts::Lines = crate::drivers::contacts::Lines {
            fg: exti_mask!($tach), door: exti_mask!($contact),
            key: exti_mask!($key), lid: exti_mask!($($lid)?),
        };
        super::pinout::fan_route!($channel);
        pub(crate) const FAN_CHANNEL: usize = $channel - 1;
        pub(crate) const BUZZER_CHANNEL: usize = $tone_channel - 1;
        pub(crate) use pac::$tone_timer as BUZZER_TIMER;
        pub(crate) const FAN_TRIGGER: pac::timer::vals::Ts = pac::timer::vals::Ts::$trigger;
        pub(crate) use peripherals::$pwm as FanPin;
        pub(crate) const CLOCKS: bus_config::Clocks =
            super::ACTIVE_TARGET.product().board.clocks;
        pub(crate) use super::ACTIVE_MOTOR as MOTOR;
        pub(crate) use embassy_stm32::{
            pac::$timer as FAN_TIMER, peripherals::$timer as FanTimer,
        };

        pub(crate) fn fan_clocked() -> bool { super::pinout::enabled!($timer) }
        pub(crate) struct Pins {
            pub(crate) fan_pwm: Peri<'static, FanPin>,
            pub(crate) tach_irq: Peri<'static, peripherals::$tach>,
            pub(crate) contact_irq: Peri<'static, peripherals::$contact>,
            pub(crate) key_irq: Peri<'static, peripherals::$key>,
            $(pub(crate) lid_irq: Peri<'static, peripherals::$lid>,)?
            pub(crate) fan_timer: Peri<'static, FanTimer>,
            pub(crate) deadline: Peri<'static, DeadlineTimer>,
            pub(crate) pm: Peri<'static, peripherals::$pm>,
            $(pub(crate) gestures: Peri<'static, peripherals::$gestures>,)?
            pub(crate) oled_spi: Peri<'static, DisplaySpi>,
            pub(crate) oled_dma: Peri<'static, peripherals::$dma>,
            pub(crate) miio: Peri<'static, peripherals::$uart>,
            #[cfg(fixed_buzzer_gate)]
            pub(crate) buzzer_timer: Peri<'static, peripherals::$tone_timer>,
            #[cfg(fixed_buzzer_gate)]
            pub(crate) buzzer: Peri<'static, peripherals::$tone_pin>,
            pub(crate) reserved: Reserved,
            $(
                pub(crate) $bus: (Peri<'static, peripherals::$controller>, pac::i2c::I2c),
                pub(crate) $scl: Peri<'static, peripherals::$scl_pin>,
                pub(crate) $sda: Peri<'static, peripherals::$sda_pin>,
            )+
            $(pub(crate) $name: Peri<'static, peripherals::$pin>,)+
        }

        pub(crate) fn pins($p: embassy_stm32::Peripherals) -> Pins {
            // Sequenced tones use a preconfigured pin. The 3H waits
            // until its fixed timer is running silently before connecting the pin.
            let $tone = $p.$tone_pin;
            Pins {
                #[cfg(fixed_buzzer_gate)]
                buzzer_timer: $p.$tone_timer,
                #[cfg(fixed_buzzer_gate)]
                buzzer: $tone,
                reserved: super::pinout::reserved_pads!($p, $reserved),
                fan_pwm: $p.$pwm,
                tach_irq: $p.$tach,
                contact_irq: $p.$contact,
                key_irq: $p.$key,
                $(lid_irq: $p.$lid,)?
                fan_timer: $p.$timer,
                deadline: $p.$deadline,
                pm: $p.$pm,
                $(gestures: $p.$gestures,)?
                oled_spi: $p.$spi,
                oled_dma: $p.$dma,
                miio: $p.$uart,
                $(
                    $bus: ($p.$controller, pac::$controller),
                    $scl: $p.$scl_pin,
                    $sda: $p.$sda_pin,
                )+
                $($name: $p.$pin,)+
            }
        }
    };
}
pub(crate) use pinout;
