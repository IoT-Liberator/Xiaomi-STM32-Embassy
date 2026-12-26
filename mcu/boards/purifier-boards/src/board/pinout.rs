//! Typed HAL resources for boards initialized by `ports/init.rs`.
//! The fan and host drivers access registers directly after the HAL takes
//! their tokens. Derive both handles from the same peripheral name.
// Name each HAL token by function while retaining its concrete type. This lets
// the HAL check pin routing and prevents claiming the same pin twice. Recovery
// must drive the same I2C controller the HAL sets up, even after clock changes.
macro_rules! pinout {
    (reserve($p:ident) $reserved:expr,
     profile: $profile:ident,
     fan_timer: $timer:ident,
     miio: $uart:ident,
     i2c { $($bus:ident: $controller:ident),+ }
     $($name:ident: $pin:ident),+ $(,)?) => {
        use embassy_stm32::{Peri, pac, peripherals};

        pub(crate) use crate::board::inputs::$profile as LINES;
        pub(crate) use crate::timing::$profile as CLOCKS;
        pub(crate) use purifier_profiles::motor::$profile as MOTOR;
        pub(crate) use embassy_stm32::{
            interrupt::$uart as HOST_IRQ, pac::$uart as HOST_UART,
            pac::$timer as FAN_TIMER, peripherals::$timer as FanTimer,
        };

        pub(crate) struct Pins {
            pub(crate) fan_timer: Peri<'static, FanTimer>,
            pub(crate) miio: Peri<'static, peripherals::$uart>,
            pub(crate) reserved: super::idle::Reserved,
            $(pub(crate) $bus: (Peri<'static, peripherals::$controller>, pac::i2c::I2c),)+
            $(pub(crate) $name: Peri<'static, peripherals::$pin>,)+
        }

        pub(crate) fn pins($p: embassy_stm32::Peripherals) -> Pins {
            Pins {
                reserved: $reserved,
                fan_timer: $p.$timer,
                miio: $p.$uart,
                $($bus: ($p.$controller, pac::$controller),)+
                $($name: $p.$pin,)+
            }
        }
    };
}
pub(crate) use pinout;
