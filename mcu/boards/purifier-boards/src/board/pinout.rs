//! One declaration supplies HAL ownership, direct register access and EXTI masks.
//! Channel numbers in the maps are one-based as in the peripheral manual.
//! The HAL checks pin routing when `init.rs` consumes Pins.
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
#[cfg(feature = "polled-io")]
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
}
#[cfg(feature = "polled-io")]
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

macro_rules! pinout {
    (profile: $profile:ident,
     fan: $timer:ident, $pwm:ident, $channel:tt, $trigger:ident,
     buzzer: $tone_timer:ident, $tone_pin:ident, $tone_channel:literal,
     reserve($p:ident, $tone:ident) $reserved:expr,
     edges { tach: $tach:ident, contact: $contact:ident, key: $key:ident $(, lid: $lid:ident)? }
     miio: $uart:ident,
     i2c { $($bus:ident: $controller:ident),+ }
     $($name:ident: $pin:ident),+ $(,)?) => {
        use embassy_stm32::{Peri, pac, peripherals};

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
        #[cfg(feature = "polled-io")]
        /// Reference layout for the bootloader of this board.
        pub(crate) const REFERENCE: slot_image::Model = purifier_profiles::wire::$profile.model;
        pub(crate) use crate::timing::$profile as CLOCKS;
        pub(crate) use purifier_profiles::motor::$profile as MOTOR;
        pub(crate) use embassy_stm32::{
            pac::$timer as FAN_TIMER, peripherals::$timer as FanTimer,
        };

        #[cfg(feature = "polled-io")]
        pub(crate) use embassy_stm32::{interrupt::$uart as HOST_IRQ, pac::$uart as HOST_UART};
        #[cfg(feature = "polled-io")]
        pub(crate) fn fan_clocked() -> bool { super::pinout::enabled!($timer) }
        pub(crate) struct Pins {
            pub(crate) fan_pwm: Peri<'static, FanPin>,
            pub(crate) tach_irq: Peri<'static, peripherals::$tach>,
            pub(crate) contact_irq: Peri<'static, peripherals::$contact>,
            pub(crate) key_irq: Peri<'static, peripherals::$key>,
            $(pub(crate) lid_irq: Peri<'static, peripherals::$lid>,)?
            pub(crate) fan_timer: Peri<'static, FanTimer>,
            pub(crate) miio: Peri<'static, peripherals::$uart>,
            #[cfg(feature = "mb3")]
            pub(crate) buzzer_timer: Peri<'static, peripherals::$tone_timer>,
            #[cfg(feature = "mb3")]
            pub(crate) buzzer: Peri<'static, peripherals::$tone_pin>,
            #[cfg(feature = "polled-io")]
            pub(crate) reserved: super::idle::Reserved,
            $(pub(crate) $bus: (Peri<'static, peripherals::$controller>, pac::i2c::I2c),)+
            $(pub(crate) $name: Peri<'static, peripherals::$pin>,)+
        }

        pub(crate) fn pins($p: embassy_stm32::Peripherals) -> Pins {
            // Sequenced tones use a preconfigured pin. The 3H waits
            // until its fixed timer is running silently before connecting the pin.
            let $tone = $p.$tone_pin;
            Pins {
                #[cfg(feature = "mb3")]
                buzzer_timer: $p.$tone_timer,
                #[cfg(feature = "mb3")]
                buzzer: $tone,
                #[cfg(feature = "polled-io")]
                reserved: $reserved,
                fan_pwm: $p.$pwm,
                tach_irq: $p.$tach,
                contact_irq: $p.$contact,
                key_irq: $p.$key,
                $(lid_irq: $p.$lid,)?
                fan_timer: $p.$timer,
                miio: $p.$uart,
                $($bus: ($p.$controller, pac::$controller),)+
                $($name: $p.$pin,)+
            }
        }
    };
}
pub(crate) use pinout;
