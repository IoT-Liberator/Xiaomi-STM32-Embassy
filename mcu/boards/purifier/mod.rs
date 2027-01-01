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

// Host inspection and the HAL consume the same routes. The optional
// reservation label names a pad that the HAL initializes in place.
#[allow(unused_macros)]
macro_rules! host_reserved_pads {
    (()) => { &[] };
    ([$($(@ $role:ident : $pad:ident =>)? $init:expr),* $(,)?]) => {
        &[$($( (stringify!($role), stringify!($pad)), )?)*]
    };
}

#[allow(unused_macros)]
macro_rules! pinout {
    (
        fan: $timer:ident, $pwm:ident, $channel:tt, $trigger:ident,
        miio: $uart:ident, particles: $pm:ident, $(gestures: $gestures:ident,)?
        display: $spi:ident, $dma:ident, $dma_irq:ident,
        i2c { $($bus:ident: $controller:ident),+ }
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
        pub(super) mod routes {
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
            #[cfg(not(target_arch = "arm"))]
            pub const HOST: super::super::HostRouting = super::super::HostRouting {
                radio: RADIO,
                particles: PARTICLES,
                fan: stringify!($pwm),
                buzzer: stringify!($tone_pin),
                buses: &[$((stringify!($bus), instance(stringify!($controller)))),+],
                pins: &[$((stringify!($name), stringify!($pin))),+],
                reserved_pads: host_reserved_pads!($reserved),
                key_line: super::super::KeyLine::$key_line,
                touch_irq: <[&str]>::first(&[$(stringify!($touch_irq))?]).is_some(),
                gestures: <[u8]>::first(&[$(instance(stringify!($gestures)))?]).copied(),
            };

            pub const RADIO: u8 = instance(stringify!($uart));
            pub const PARTICLES: u8 = instance(stringify!($pm));
            $(pub const GESTURES: u8 = instance(stringify!($gestures));)?
            pub const MOTOR_TIMER: u8 = instance(stringify!($timer));
            pub const DISPLAY: u8 = instance(stringify!($spi));
            const fn has_role(names: &[&str], role: &[u8]) -> bool {
                let mut i = 0;
                while i < names.len() {
                    if super::super::role_is(names[i], role) {
                        return true;
                    }
                    i += 1;
                }
                false
            }

            const fn key_gpio_count(names: &[&str]) -> u8 {
                has_role(names, b"key") as u8
                    + has_role(names, b"key2") as u8
                    + has_role(names, b"key3") as u8
            }

            const fn key_bus(roles: &[(&str, u8)], role: &[u8]) -> Option<u8> {
                let mut i = 0;
                while i < roles.len() {
                    if super::super::role_is(roles[i].0, role) {
                        return Some(roles[i].1);
                    }
                    i += 1;
                }
                None
            }

            pub const KEYS: super::super::KeyRoutes = super::super::KeyRoutes {
                gpio: key_gpio_count(&[$(stringify!($name)),+]),
                rear: has_role(&[$(stringify!($name)),+], b"rear_button"),
                touch_irq: <[&str]>::first(&[$(stringify!($touch_irq))?]).is_some(),
                shared_touch_reader: matches!(super::super::KeyLine::$key_line, super::super::KeyLine::SharedInterrupt),
                touch_bus: key_bus(&[$((stringify!($bus), instance(stringify!($controller)))),+], b"touch"),
                climate_bus: key_bus(&[$((stringify!($bus), instance(stringify!($controller)))),+], b"climate"),
                gestures: <[u8]>::first(&[$(instance(stringify!($gestures)))?]).copied(),
            };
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
        const EEPROM_DEVICE: &[bus_config::I2cDevice] = &[bus_config::I2cDevice {
            address: $pins.eeprom.addresses[0],
            ..EEPROM
        }];
        const EEPROM_BUS: I2cBus = I2cBus::standard($pins.eeprom_instance(), EEPROM_DEVICE);
        const SERIAL: &[UartPort] = &[
            UartPort::new($pins.radio_uart.instance, RADIO),
            UartPort::new($pins.pms_uart.instance, PARTICLES),
        ];
        const CLIMATE_ROUTE: (u8, bus_config::I2cDevice) = match $pins.climate {
            Some(route) => (
                route.instance,
                bus_config::I2cDevice {
                    address: route.address,
                    ..SHT4X
                },
            ),
            // This entry is never exposed when no climate bus is fitted.
            None => (0, SHT4X),
        };
        const CLIMATE_DEVICE: &[bus_config::I2cDevice] = &[CLIMATE_ROUTE.1];
        const I2C: &[I2cBus] = if $pins.climate.is_some() {
            &[
                EEPROM_BUS,
                I2cBus::standard(CLIMATE_ROUTE.0, CLIMATE_DEVICE),
            ]
        } else {
            &[EEPROM_BUS]
        };
        bus_config::Buses {
            spi: None,
            i2c: I2C,
            serial: SERIAL,
        }
    }};
}

/// Wiring consumed by the compiled HAL key readers.
#[derive(Clone, Copy)]
pub(crate) struct KeyRoutes {
    pub(crate) gpio: u8,
    pub(crate) rear: bool,
    pub(crate) touch_irq: bool,
    pub(crate) shared_touch_reader: bool,
    pub(crate) touch_bus: Option<u8>,
    pub(crate) climate_bus: Option<u8>,
    pub(crate) gestures: Option<u8>,
}

const fn role_is(name: &str, role: &[u8]) -> bool {
    let name = name.as_bytes();
    if name.len() != role.len() {
        return false;
    }
    let mut i = 0;
    while i < name.len() {
        if name[i] != role[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// Electrical tone output available on a board. This chooses a driver,
/// independently of which events produce sound.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Buzzer {
    /// Fixed-frequency PWM with a timed gate.
    Gate,
    /// PWM periods counted by a timer interrupt.
    Sequenced,
    /// PWM with a separate chime striker.
    Chime,
}

/// Channels that the physical output driver can activate.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stages {
    /// No high-voltage output fitted.
    None,
    /// Switched ionizer.
    Ionizer,
    /// Separate plasma and UV outputs.
    PlasmaAndUv,
}

/// Role of the primary OLED key interrupt. A dedicated controller is
/// acknowledged by its reader. Scanned panels latch a pulse until sampled.
#[derive(Clone, Copy, Eq, PartialEq, Debug)]
pub enum KeyLine {
    /// Controller with its own bus. Rear button sampling is independent.
    DedicatedInterrupt,
    /// Active-low interrupt serviced on the shared climate bus.
    SharedInterrupt,
    /// Active-low GPIO button.
    ActiveLow,
    /// Active-high GPIO button.
    ActiveHigh,
}

impl KeyLine {
    /// Whether an interrupt must be masked until a task rearms it.
    #[must_use]
    pub const fn rearm_after_read(self) -> bool {
        matches!(self, Self::DedicatedInterrupt)
    }

    /// Level or interrupt assertion between edges.
    #[must_use]
    pub const fn asserted(self, high: bool) -> bool {
        high == matches!(self, Self::ActiveHigh | Self::DedicatedInterrupt)
    }
}

/// Host-only inspection of the named pins in the HAL routing declaration.
#[cfg(not(target_arch = "arm"))]
#[derive(Clone, Copy, Debug)]
pub struct HostRouting {
    /// Radio link UART.
    pub radio: u8,
    /// Particle measurement UART.
    pub particles: u8,
    /// Output pad for the motor waveform.
    pub fan: &'static str,
    /// Output pad for the buzzer waveform.
    pub buzzer: &'static str,
    /// I²C controller instance by wiring role.
    pub buses: &'static [(&'static str, u8)],
    /// GPIO or peripheral identifier by wiring role.
    pub pins: &'static [(&'static str, &'static str)],
    /// Named GPIO pads reserved by the initial board setup.
    pub reserved_pads: &'static [(&'static str, &'static str)],
    /// Electrical assertion and purpose of the primary key or interrupt.
    pub key_line: KeyLine,
    /// An independent touch-controller interrupt is routed.
    pub touch_irq: bool,
    /// Serial gesture controller, if present.
    pub gestures: Option<u8>,
}

#[cfg(not(target_arch = "arm"))]
impl HostRouting {
    /// Named wiring identifier, if the role is populated on this assembly.
    pub const fn pin(self, role: &str) -> Option<&'static str> {
        match Self::named_pad(self.pins, role) {
            Some(pin) => Some(pin),
            None => Self::named_pad(self.reserved_pads, role),
        }
    }

    const fn named_pad(pads: &[(&str, &'static str)], role: &str) -> Option<&'static str> {
        let mut i = 0;
        while i < pads.len() {
            if role_is(pads[i].0, role.as_bytes()) {
                return Some(pads[i].1);
            }
            i += 1;
        }
        None
    }

    /// I²C instance serving the named role.
    pub const fn bus(self, role: &str) -> Option<u8> {
        let mut i = 0;
        while i < self.buses.len() {
            if role_is(self.buses[i].0, role.as_bytes()) {
                return Some(self.buses[i].1);
            }
            i += 1;
        }
        None
    }
}

#[cfg(not(target_arch = "arm"))]
impl Board {
    /// The external oscillator selected by the physical board.
    pub const fn crystal_hz(&self) -> u32 {
        match self.clocks.oscillator {
            Oscillator::Internal => 0,
            Oscillator::Crystal(hz) => hz,
        }
    }

    /// Whether a key controller shares the climate I²C bus.
    pub const fn has_shared_touch_reader(&self) -> bool {
        matches!(self.key_routes(), Some(routes) if routes.shared_touch_reader)
    }
}

/// Electrical level when an interlock is open.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OpenLevel {
    /// A low input indicates an opening.
    Low,
    /// A high input indicates an opening.
    High,
}

impl OpenLevel {
    /// Interpret a sampled pin level.
    pub const fn is_open(self, high: bool) -> bool {
        high == matches!(self, Self::High)
    }
}

/// Filter door and, where fitted, the upper lid.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Contacts {
    /// Filter compartment contact.
    pub door: OpenLevel,
    /// Upper lid contact, if fitted.
    pub lid: Option<OpenLevel>,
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
    /// Electrical assertion levels for the fitted safety contacts.
    pub contacts: Contacts,
    /// Named HAL connections for host inspection. Segment routing is numeric.
    #[cfg(not(target_arch = "arm"))]
    pub host_routing: Option<HostRouting>,
    /// Output controller of the installed sounder.
    pub buzzer: Buzzer,
    /// Routed air-treatment outputs, even if a product does not enable them.
    pub stages: Stages,
    /// Available PWM channels for air and key indicators, respectively.
    pub indicator_channels: (u8, u8),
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
    /// Permitted operations on the particle control line, independent of UART TX.
    pub particle_control: ParticleControl,
}

/// A high level during sampling is not evidence that the line switches a
/// supply. Keep reset pulses and scheduled operation separately qualified.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ParticleControl {
    /// Retain the observed startup level. No qualified transitions.
    Fixed,
    /// Only a low recovery pulse was demonstrated.
    RecoveryOnly {
        /// Recovery pulse duration in milliseconds.
        low_ms: u16,
    },
    /// The line follows the acquisition schedule. A recovery pulse is optional.
    Scheduled {
        /// Low pulse duration when recovery has also been demonstrated.
        recovery_low_ms: Option<u16>,
    },
}

impl ParticleControl {
    /// Duration of the supported low pulse, including tick rounding.
    pub const fn recovery_ms(self) -> Option<u16> {
        match self {
            Self::Fixed => None,
            Self::RecoveryOnly { low_ms } => Some(low_ms),
            Self::Scheduled { recovery_low_ms } => recovery_low_ms,
        }
    }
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
    pub(crate) const fn key_routes(&self) -> Option<KeyRoutes> {
        let Routing::Hal(wiring) = self.routing else {
            return None;
        };
        match wiring {
            #[cfg(any(full_catalogue, feature = "wiring-ac-m6-b01"))]
            crate::Hardware::AcM6B01 => Some(ac_m6_b01::routes::KEYS),
            #[cfg(any(full_catalogue, feature = "wiring-meb1"))]
            crate::Hardware::Meb1Board => Some(meb1_board::routes::KEYS),
            #[cfg(any(full_catalogue, feature = "wiring-mb5"))]
            crate::Hardware::Mb5Board => Some(mb5_board::routes::KEYS),
            #[cfg(any(full_catalogue, feature = "wiring-ac-m15-sc-b01"))]
            crate::Hardware::AcM15ScB01 => Some(ac_m15_sc_b01::routes::KEYS),
            #[cfg(any(full_catalogue, feature = "wiring-za1"))]
            crate::Hardware::Za1Board => Some(za1_board::routes::KEYS),
        }
    }

    /// Address of the uniquely installed device with this role.
    pub const fn i2c_address(&self, role: bus_config::I2cDevice) -> Option<u8> {
        self.find_i2c_address(None, role)
    }

    /// All bound devices in this assembly must have unique roles.
    pub(crate) const fn check_i2c_roles(&self) -> Result<(), &'static str> {
        match bus_config::I2cBus::check_roles(self.buses.i2c) {
            Ok(()) => Ok(()),
            Err(_) => Err("ambiguous I2C device role: declare the role once per board"),
        }
    }

    /// Address of the IRQ-driven controller on the dedicated touch bus.
    pub const fn dedicated_touch_address(&self) -> Option<u8> {
        match self.key_routes() {
            Some(routes) => self.key_i2c_address(routes.touch_bus, crate::devices::TOUCH),
            None => None,
        }
    }

    /// Address of the shared touch controller on the climate bus.
    pub const fn shared_touch_address(&self) -> Option<u8> {
        match self.key_routes() {
            Some(routes) => self.key_i2c_address(routes.climate_bus, crate::devices::CKS05T),
            None => None,
        }
    }

    const fn key_i2c_address(
        &self,
        instance: Option<u8>,
        role: bus_config::I2cDevice,
    ) -> Option<u8> {
        match instance {
            Some(instance) => self.find_i2c_address(Some(instance), role),
            None => None,
        }
    }

    const fn find_i2c_address(
        &self,
        instance: Option<u8>,
        role: bus_config::I2cDevice,
    ) -> Option<u8> {
        match bus_config::I2cBus::route(self.buses.i2c, role.role, instance) {
            Ok(Some(route)) => Some(route.address),
            Ok(None) => None,
            Err(_) => panic!("ambiguous I2C device role in board wiring"),
        }
    }

    pub(crate) const fn has_gesture_uart(&self, instance: Option<u8>) -> bool {
        let Some(instance) = instance else {
            return false;
        };
        let mut i = 0;
        while i < self.buses.serial.len() {
            let port = self.buses.serial[i];
            if port.instance == instance
                && port.device.baud == crate::devices::GESTURES.baud
                && role_is(port.device.name, crate::devices::GESTURES.name.as_bytes())
            {
                return true;
            }
            i += 1;
        }
        false
    }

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
    fn installation_supplies_the_address_without_changing_the_device_role() {
        use crate::devices::{EEPROM, TOUCH};
        use bus_config::{I2cBus, I2cDevice};

        const STORAGE: I2cDevice = I2cDevice {
            name: "alternate EEPROM label",
            address: 0x51,
            ..EEPROM
        };
        const CONTROLLER: I2cDevice = I2cDevice {
            name: "alternate touch label",
            address: 0x11,
            ..TOUCH
        };
        const BUSES: &[I2cBus] = &[
            I2cBus::standard(ac_m6_b01::routes::storage, &[STORAGE]),
            I2cBus::standard(ac_m6_b01::routes::touch, &[CONTROLLER]),
        ];
        let alternate = Board {
            buses: Buses {
                i2c: BUSES,
                ..AC_M6_B01.buses
            },
            ..AC_M6_B01
        };
        assert_eq!(alternate.i2c_address(EEPROM), Some(0x51));
        assert_eq!(alternate.dedicated_touch_address(), Some(0x11));
        assert_eq!(AC_M6_B01.i2c_address(EEPROM), Some(0x50));
        assert_eq!(AC_M6_B01.dedicated_touch_address(), Some(0x10));
        assert_eq!(MEB1_BOARD.shared_touch_address(), Some(0x15));
    }

    #[test]
    fn ambiguous_role_has_a_physical_binding_diagnostic() {
        use crate::devices::{EEPROM, RFID};
        use bus_config::I2cBus;

        const SOURCE: &crate::Product = crate::Model::Mb3.product();
        static WIRING: Board = Board {
            buses: Buses {
                i2c: &[
                    I2cBus::standard(1, &[EEPROM]),
                    I2cBus::standard(
                        3,
                        &[
                            RFID,
                            bus_config::I2cDevice {
                                name: "same role on another bus",
                                address: 0x51,
                                ..EEPROM
                            },
                        ],
                    ),
                ],
                ..SOURCE.board.buses
            },
            ..*SOURCE.board
        };
        let product = crate::Product {
            board: &WIRING,
            ..*SOURCE
        };
        assert_eq!(
            product.check_bindings(),
            Err("ambiguous I2C device role: declare the role once per board"),
        );
    }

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
