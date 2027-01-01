//! Physical assemblies. A provisional name identifies a wiring map while
//! the actual PCB marking remains unknown. HAL routing names the bus instances
//! and pins together; segment assemblies use the register adapter's numeric pins.
//! See mcu/boards/purifier-boards/src/lib.rs for the drivers bound to these pins.
use crate::boot::ResetCircuit;
use crate::{
    memory::Reservations,
    sensors::{Climate, GasPort},
};
use appliance::Evidence;
use bus_config::{Buses, Clocks, Oscillator};
use processors::Processor;

const MEGAHERTZ: u32 = 1_000_000;

// Read the bus roles from the same pinout used by the peripheral adapter.
// Only the adapter needs the rest of the pin and interrupt assignments.
#[allow(unused_macros)]
macro_rules! pinout {
    (
        fan: $timer:ident, $pwm:ident, $channel:tt, $trigger:ident,
        miio: $uart:ident, particles: $pm:ident, $(gestures: $gestures:ident,)?
        display: $spi:ident, $dma:ident, $dma_irq:ident,
        i2c { $($bus:ident: $controller:ident),+ }
        hal { $($hardware:tt)* }
    ) => {
        mod routes {
            const fn instance(peripheral: &str) -> u8 {
                let digits = match peripheral.as_bytes() {
                    [b'T', b'I', b'M', rest @ ..]
                    | [b'S', b'P', b'I', rest @ ..]
                    | [b'I', b'2', b'C', rest @ ..]
                    | [b'U', b'A', b'R', b'T', rest @ ..]
                    | [b'U', b'S', b'A', b'R', b'T', rest @ ..] => rest,
                    _ => panic!("unsupported peripheral in the HAL wiring declaration"),
                };
                match digits {
                    [digit @ b'1'..=b'9'] => *digit - b'0',
                    [tens @ b'1'..=b'9', units @ b'0'..=b'9'] => 10 * (*tens - b'0') + (*units - b'0'),
                    _ => panic!("wiring peripheral identifier must end in an instance from 1 to 99"),
                }
            }

            const _: () = assert!(instance("TIM12") == 12);
            pub const RADIO: u8 = instance(stringify!($uart));
            pub const PARTICLES: u8 = instance(stringify!($pm));
            $(pub const GESTURES: u8 = instance(stringify!($gestures));)?
            pub const MOTOR_TIMER: u8 = instance(stringify!($timer));
            pub const DISPLAY: u8 = instance(stringify!($spi));
            $(
                #[allow(non_upper_case_globals)]
                pub const $bus: u8 = instance(stringify!($controller));
            )+
        }
    };
}

// The segment adapter binds numeric instances directly. Derive the
// inspection and timing description from those same physical routes.
#[allow(unused_macros)]
macro_rules! segment_buses {
    ($pins:path) => {{
        use crate::devices::{EEPROM, PARTICLES, RADIO, SHT4X};
        use bus_config::{I2cBus, UartPort};
        const EEPROM_BUS: I2cBus = I2cBus::standard($pins.eeprom_instance(), &[EEPROM]);
        const SERIAL: &[UartPort] = &[
            UartPort::new($pins.radio_uart.instance, RADIO),
            UartPort::new($pins.pms_uart.instance, PARTICLES),
        ];
        const I2C: &[I2cBus] = match $pins.climate {
            Some(climate) => &[EEPROM_BUS, I2cBus::standard(climate.instance, &[SHT4X])],
            None => &[EEPROM_BUS],
        };
        bus_config::Buses {
            spi: None,
            i2c: I2C,
            serial: SERIAL,
        }
    }};
}

/// The same processor description can model more than one board.
/// Markings and the compatible HAL are deliberately separate.
pub struct Board {
    /// Stable assembly identifier. A provisional key names routing, not a PCB marking.
    pub key: &'static str,
    /// Printed identifier or a provisional routing name.
    pub id: &'static str,
    /// PCB revision, independent of any firmware version.
    pub revision: Evidence<&'static str>,
    /// Observed or inferred part marking on the MCU.
    pub marking: Evidence<&'static str>,
    /// Physical route to the selected pin binding.
    pub routing: Routing,
    /// Timer whose compare channel drives the motor output.
    pub motor_timer: u8,
    /// Silicon features and limits.
    pub processor: &'static Processor,
    /// Resolved clock tree for this assembly.
    pub clocks: Clocks,
    /// Attached devices and shared electrical limits.
    pub buses: Buses,
    /// SRAM owned by startup or peripherals outside normal linker sections.
    pub reservations: Reservations,
    /// Reset flags and retention across loss of main power.
    pub reset: ResetCircuit,
    /// Climate acquisition and conversion, if fitted.
    pub climate: Option<Climate>,
    /// Gas sensor population and probing policy.
    pub gas: Option<GasPort>,
    /// Whether to probe the alternate contactless reader.
    pub alternate_reader: bool,
    /// Qualified recovery pulse. Absent where no such action is known.
    pub particle_recovery_ms: Option<u16>,
}

/// The HAL requires typed pin handles. The register adapter consumes pin numbers.
#[derive(Clone, Copy)]
pub enum Routing {
    /// Assembly binding for the typed peripheral adapter.
    Hal(crate::Hardware),
    /// Pins for the two-wire or three-wire segment panel assembly.
    Segment(&'static segment_pins::SegmentPins),
}

impl Routing {
    /// The register startup masks peripheral interrupts and directs every
    /// unexpected IRQ to the motor cutoff. The HAL binds individual handlers.
    pub const fn traps_external_irqs(self) -> bool {
        matches!(self, Self::Segment(_))
    }
}

impl Board {
    /// Whether the wired motor timer accepts a direct 32-bit PWM period.
    pub const fn supports_direct_32bit_period(&self) -> bool {
        self.processor.has_32bit_timer(self.motor_timer)
    }

    /// Select the physical pin map when instantiating the HAL adapter.
    pub const fn hardware(&self) -> crate::Hardware {
        match self.routing {
            Routing::Hal(hardware) => hardware,
            Routing::Segment(_) => panic!("register pin map cannot supply HAL pin handles"),
        }
    }
}

#[cfg(any(full_catalogue, feature = "wiring-ac-m6-b01"))]
mod ac_m6_b01;
pub mod segment_pins;
#[cfg(any(full_catalogue, feature = "wiring-mb4", feature = "wiring-mb4a"))]
mod three_c;
#[cfg(any(full_catalogue, feature = "wiring-mb4", feature = "wiring-mb4a"))]
mod three_c_pins;
#[cfg(any(full_catalogue, feature = "wiring-ac-m6-b01"))]
pub use ac_m6_b01::AC_M6_B01;
#[cfg(any(full_catalogue, feature = "wiring-meb1"))]
mod meb1_board;
#[cfg(any(full_catalogue, feature = "wiring-meb1"))]
pub use meb1_board::MEB1_BOARD;
#[cfg(any(full_catalogue, feature = "wiring-mb5"))]
mod mb5_board;
#[cfg(any(full_catalogue, feature = "wiring-mb5"))]
pub use mb5_board::MB5_BOARD;
#[cfg(any(full_catalogue, feature = "wiring-ac-m15-sc-b01"))]
mod ac_m15_sc_b01;
#[cfg(any(full_catalogue, feature = "wiring-ac-m15-sc-b01"))]
pub use ac_m15_sc_b01::AC_M15_SC_B01;
#[cfg(any(full_catalogue, feature = "wiring-za1"))]
mod za1_board;
#[cfg(any(full_catalogue, feature = "wiring-za1"))]
pub use za1_board::ZA1_BOARD;
#[cfg(any(full_catalogue, feature = "wiring-mb4"))]
mod mb4_board;
#[cfg(any(full_catalogue, feature = "wiring-mb4"))]
pub use mb4_board::MB4_BOARD;
#[cfg(any(full_catalogue, feature = "wiring-mb4a"))]
mod mb4a_board;
#[cfg(any(full_catalogue, feature = "wiring-mb4a"))]
pub use mb4a_board::MB4A_BOARD;
#[cfg(any(full_catalogue, feature = "wiring-rmb1"))]
mod rmb1_board;
#[cfg(any(full_catalogue, feature = "wiring-rmb1"))]
pub use rmb1_board::RMB1_BOARD;

#[cfg(all(test, full_catalogue))]
mod tests {
    use super::*;

    #[test]
    fn direct_period_width_depends_on_both_the_processor_and_the_wired_timer() {
        assert!(AC_M6_B01.supports_direct_32bit_period());
        for board in [
            MEB1_BOARD,
            MB5_BOARD,
            AC_M15_SC_B01,
            ZA1_BOARD,
            MB4_BOARD,
            MB4A_BOARD,
            RMB1_BOARD,
        ] {
            assert!(!board.supports_direct_32bit_period(), "{}", board.id);
        }
        let other_timer = Board {
            motor_timer: MEB1_BOARD.motor_timer,
            ..AC_M6_B01
        };
        assert!(!other_timer.supports_direct_32bit_period());
        // GD32 TIM2 is 16-bit. The same timer number on the F412 is 32-bit.
        let other_processor = Board {
            processor: AC_M6_B01.processor,
            ..MB5_BOARD
        };
        assert!(other_processor.supports_direct_32bit_period());
    }
}
