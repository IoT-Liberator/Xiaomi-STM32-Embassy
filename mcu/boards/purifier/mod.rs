//! Physical assemblies. A provisional name identifies a wiring map while
//! the actual PCB marking remains unknown. The same schematic vocabulary feeds
//! the typed peripheral adapter and the numeric register adapter.
//! See mcu/boards/purifier-boards/src/lib.rs for the drivers bound to these pins.
use crate::boot::ResetCircuit;
use crate::{
    memory::Reservations,
    sensors::{ClimateSensor, GasPort, GasSensor},
};
use appliance::Evidence;
use bus_config::{Buses, Clocks, Oscillator};
use processors::Processor;

pub mod display;
pub mod indicators;

const MEGAHERTZ: u32 = 1_000_000;

#[macro_use]
#[path = "../board.rs"]
mod declaration;

#[macro_use]
mod schematic;

#[macro_use]
mod connections;

#[macro_use]
mod segment_schematic;

// The segment adapter binds numeric instances directly. Derive the
// inspection and timing description from those same physical routes.
#[allow(unused_macros)]
macro_rules! segment_buses {
    ($pins:path) => {{
        use crate::devices::{PARTICLES, RADIO};
        use bus_config::{I2cBus, UartPort};
        const SERIAL: &[UartPort] = &[
            UartPort::new($pins.radio_uart.instance, RADIO),
            UartPort::new($pins.particles.uart.instance, PARTICLES),
        ];
        const COUNT: usize = $pins.i2c.len();
        const I2C: [I2cBus; COUNT] = {
            let mut buses = [I2cBus::standard(0, &[]); COUNT];
            let mut i = 0;
            while i < COUNT {
                buses[i] = $pins.i2c[i].bus();
                i += 1;
            }
            buses
        };
        bus_config::Buses {
            spi: None,
            i2c: &I2C,
            serial: SERIAL,
        }
    }};
}

/// I²C controller owners in the buffered adapter, independent of the number of devices.
pub const BUFFERED_I2C_CAPACITY: usize = 2;

/// Available key inputs and I²C controllers of the compiled HAL adapter.
/// An additional physical bus beyond [BUFFERED_I2C_CAPACITY] requires a new owner.
#[derive(Clone, Copy, Debug)]
pub struct HalRoutes {
    motor_supply: MotorSupply,
    reader_probe: Option<crate::sensors::RfidProbe>,
    measurement: Option<crate::sensors::Sht4xAcquisition>,
    pub(crate) display: Option<u8>,
    pub(crate) lid: bool,
    pub(crate) gpio: u8,
    pub(crate) rear: bool,
    pub(crate) touch_irq: bool,
    pub(crate) shared_touch_reader: bool,
    i2c: &'static [u8],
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

/// Electrical topology of the motor's supply, independent of the command waveform.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MotorSupply {
    /// No switched supply controlled by the MCU.
    Unswitched,
    /// Separate supply and release signals, sequenced around motor operation.
    Sequenced,
    /// Separate rail latched after power-on until the grille opens.
    Latched,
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
    /// Rising interrupt on a dedicated bus. Rear button sampling is independent.
    DedicatedRising,
    /// Active-low interrupt serviced on the shared climate bus.
    SharedFalling,
    /// Active-low GPIO button.
    ActiveLow,
    /// Active-high GPIO button.
    ActiveHigh,
}

impl KeyLine {
    /// Rear and auxiliary GPIO keys use the active-low wiring contract.
    pub const AUXILIARY_GPIO: Self = Self::ActiveLow;

    /// Whether an interrupt must be masked until a task rearms it.
    #[must_use]
    pub const fn rearm_after_read(self) -> bool {
        matches!(self, Self::DedicatedRising)
    }

    /// Level or interrupt assertion between edges.
    #[must_use]
    pub const fn asserted(self, high: bool) -> bool {
        high == matches!(self, Self::ActiveHigh | Self::DedicatedRising)
    }
}

/// Physical drive inversion after the compare unit.
#[derive(Clone, Copy)]
pub enum Polarity {
    /// PWM mode 1.
    ActiveHigh,
    /// Inverted PWM mode 1.
    ActiveLow,
}

#[allow(dead_code)]
const fn vector(name: &str) -> processors::resources::SoftwareVector {
    use processors::resources::SoftwareVector::*;
    match name.as_bytes() {
        b"SDIO" => Sdio,
        b"SPI3" => Spi3,
        b"SPI4" => Spi4,
        _ => panic!("unavailable software vector"),
    }
}

#[allow(dead_code)]
const fn stages(outputs: &[&str]) -> Stages {
    let mut i = 0;
    let mut mask = 0;
    while i < outputs.len() {
        mask |= match outputs[i].as_bytes() {
            b"ionizer" => 1,
            b"plasma" => 2,
            b"uv" => 4,
            b"strike" => 0,
            _ => panic!("unknown controlled pad"),
        };
        i += 1;
    }
    match mask {
        0 => Stages::None,
        1 => Stages::Ionizer,
        6 => Stages::PlasmaAndUv,
        _ => panic!("conflicting treatment stages"),
    }
}

/// Physical two-wire connection exposed for host assembly.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct I2cConnection {
    /// One-based MCU controller number.
    pub instance: u8,
    /// Clock pad.
    pub scl: &'static str,
    /// Data pad.
    pub sda: &'static str,
    /// Maximum configured electrical mode for the board.
    pub mode: &'static str,
    /// GPIO slew configured by the HAL.
    pub slew: &'static str,
    /// Whether the HAL also enables internal pull-ups.
    pub internal_pullups: bool,
    /// Additional GPIO signals associated with addressed targets.
    pub controls: &'static [I2cSignal],
}

/// Host-visible GPIO signal associated with one device on a two-wire bus.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct I2cSignal {
    /// Seven-bit device address.
    pub address: u8,
    /// Physical signal name.
    pub signal: &'static str,
    /// Board pin wired to the signal.
    pub pin: &'static str,
}

/// Host-visible asynchronous serial route and attached control signals.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct UartConnection {
    /// One-based MCU controller number.
    pub instance: u8,
    /// Exact controller label on the processor.
    pub controller: &'static str,
    /// MCU transmit pad.
    pub tx: &'static str,
    /// MCU receive pad.
    pub rx: &'static str,
    /// Electrical configuration after the HAL sets up the port.
    pub pads: &'static str,
    /// Extra control signals and board pads.
    pub control: &'static [(&'static str, &'static str)],
}

// Only build tools need the ordering. The MCU compiles one sequence.
#[allow(dead_code)]
enum SensorStart {
    BeforeI2c,
    AfterI2c,
}
#[allow(dead_code)]
enum ReaderStart {
    BeforeDisplay,
    AfterDisplayPins,
}

/// Electrical connections used by the static plan, host tools and hardware adapter.
#[derive(Clone, Copy, Debug)]
pub struct Schematic {
    /// Driver requirements derived from these same connections.
    pub components: HalRoutes,
    /// Source file consumed again by the typed adapter.
    pub definition: &'static str,
    /// Chip-select and clock pull settings overridden after SPI setup.
    pub display_pulls: Option<(&'static str, &'static str)>,
    /// Visible pixels when a display is attached.
    pub display_geometry: Option<(u16, u16)>,
    /// Controller init and external reset timing of the attached OLED.
    pub display_startup: Option<display::DisplayStartup>,
    /// Validated motor compare output.
    pub motor_output: processors::resources::TimerChannel,
    /// Invert the drive output.
    pub motor_active_low: bool,
    /// Feedback edge selected by the interface circuit.
    pub feedback: crate::motor::Edge,
    /// Motor pad slew.
    pub slew: &'static str,
    /// One-pulse cutoff timer.
    pub deadline: u8,
    /// Embassy time driver timer.
    pub timebase: u8,
    /// Motor dispatch software interrupt.
    pub dispatch: processors::resources::SoftwareVector,
    /// Interrupt executor.
    pub executor: processors::resources::SoftwareVector,
    /// Buzzer waveform route.
    pub tone: processors::resources::TimerChannel,
    /// Door sense resistor.
    pub door_pull: &'static str,
    /// Primary key resistor.
    pub key_pull: &'static str,
    /// Pull resistors on the remaining GPIO keys in wiring order.
    pub auxiliary_pulls: &'static [&'static str],
    /// Loader handoff resets peripheral blocks around this held line.
    pub handoff_high: Option<&'static str>,
    /// Latched high during setup.
    pub hold_high: &'static [&'static str],
    /// Latched high with a pull-up.
    pub pulled_high: Option<&'static str>,
    /// Uncharacterized pads reserved without driving them.
    pub untouched: &'static [&'static str],
    /// Reserved diagnostic controller.
    pub diagnostic_instance: Option<u8>,
    /// Initial outputs with a declared startup level, in pin and signal order.
    pub initial_levels: &'static [(&'static str, &'static str)],
    /// Wait for both I²C controllers before driving the particle control.
    pub sensor_after_i2c: bool,
    /// Drive RFID reset before preparing the display pins.
    pub reader_before_display: bool,
    /// Reserved pads of the unstarted diagnostic port.
    pub diagnostic: Option<&'static str>,
    /// Idle configuration of the diagnostic pair.
    pub diagnostic_style: Option<&'static str>,
    /// Radio link UART.
    pub radio: u8,
    /// Particle measurement UART.
    pub particles: u8,
    /// Output pad for the motor waveform.
    pub fan: &'static str,
    /// Output pad for the buzzer waveform.
    pub buzzer: &'static str,
    /// I²C controllers and their physical pins.
    pub i2c: &'static [I2cConnection],
    /// Serial controllers and their physical pins.
    pub serial: &'static [UartConnection],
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

impl Schematic {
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
}

impl Board {
    /// Derive the gas acquisition policy from the attached I²C role.
    ///
    /// # Errors
    /// One acquisition task cannot own both a probe and a fitted device.
    pub const fn gas_sensor(&self) -> Result<Option<GasSensor>, &'static str> {
        use crate::devices::{GAS_PROBE, SGP30};
        match (self.i2c_route(SGP30), self.i2c_route(GAS_PROBE)) {
            (Some(route), None) => Ok(Some(GasSensor {
                route,
                port: GasPort::Fitted,
            })),
            (None, Some(route)) => Ok(Some(GasSensor {
                route,
                port: GasPort::Optional,
            })),
            (None, None) => Ok(None),
            (Some(_), Some(_)) => Err("declare one SGP30 or optional gas probe"),
        }
    }

    /// The external oscillator selected by the physical board.
    pub const fn crystal_hz(&self) -> u32 {
        match self.clocks.oscillator {
            Oscillator::Internal => 0,
            Oscillator::Crystal(hz) => hz,
        }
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
    /// Output controller of the installed sounder.
    pub buzzer: Buzzer,
    /// Routed air-treatment outputs, even if a product does not enable them.
    pub stages: Stages,
    /// PWM timer banks and their physically routed indicator pads.
    pub indicators: &'static [indicators::Bank],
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
        /// Required minimum recovery pulse duration in milliseconds.
        minimum_low_ms: u16,
    },
    /// The line follows the acquisition schedule. A recovery pulse is optional.
    Scheduled {
        /// Minimum low pulse duration when recovery has also been demonstrated.
        minimum_low_ms: Option<u16>,
    },
}

impl ParticleControl {
    /// Duration of the supported low pulse, including tick rounding.
    pub const fn recovery_ms(self) -> Option<u16> {
        // The falling edge may be almost one millisecond after its integer
        // timestamp. Wait one more tick to guarantee the specified minimum.
        let minimum = match self {
            Self::Fixed => return None,
            Self::RecoveryOnly { minimum_low_ms } => minimum_low_ms,
            Self::Scheduled {
                minimum_low_ms: Some(ms),
            } => ms,
            Self::Scheduled {
                minimum_low_ms: None,
            } => return None,
        };
        Some(
            minimum
                .checked_add(1)
                .expect("particle recovery pulse too long"),
        )
    }
}

/// The HAL requires typed pin handles. The register adapter consumes pin numbers.
#[derive(Clone, Copy)]
pub enum Routing {
    /// Assembly binding for the typed peripheral adapter.
    Hal(crate::Hardware, &'static Schematic),
    /// Pins for the two-wire or three-wire segment panel assembly.
    Segment(&'static segment_pins::SegmentPins),
}

impl Routing {
    /// Keep a typed adapter while substituting a complete set of connections.
    pub const fn with_schematic(self, wiring: &'static Schematic) -> Self {
        match self {
            Self::Hal(id, _) => Self::Hal(id, wiring),
            Self::Segment(_) => panic!("register wiring requires SegmentPins"),
        }
    }

    /// The register startup masks peripheral interrupts and directs every
    /// unexpected IRQ to the motor cutoff. The HAL binds individual handlers.
    pub const fn traps_external_irqs(self) -> bool {
        matches!(self, Self::Segment(_))
    }
}

impl Board {
    /// One physical wiring source for compile-time HAL ownership, host tools and simulation.
    pub const fn schematic(&self) -> Option<Schematic> {
        match self.routing {
            Routing::Hal(_, wiring) => Some(*wiring),
            Routing::Segment(_) => None,
        }
    }

    pub(crate) const fn hal_routes(&self) -> Option<HalRoutes> {
        match self.routing {
            Routing::Hal(_, wiring) => Some(wiring.components),
            Routing::Segment(_) => None,
        }
    }

    /// Installed temperature and humidity IC, derived from the bus attachments.
    pub const fn climate_sensor(&self) -> Option<ClimateSensor> {
        use crate::devices::{SHT3X, SHT4X};
        if let Some(route) = self.i2c_route(SHT3X) {
            Some(ClimateSensor::Sht3x(route))
        } else if let Some(route) = self.i2c_route(SHT4X) {
            let measurement = match self.routing {
                Routing::Hal(_, wiring) => wiring.components.measurement,
                Routing::Segment(pins) => pins.climate().expect("SHT4x bus").measurement,
            };
            Some(ClimateSensor::Sht4x {
                route,
                acquisition: measurement.expect("SHT4x attachment requires a measurement policy"),
            })
        } else {
            None
        }
    }

    /// Controller and address of the uniquely installed device with this role.
    pub const fn i2c_route(&self, device: bus_config::I2cDevice) -> Option<bus_config::I2cRoute> {
        match bus_config::I2cBus::route(self.buses.i2c, device.role, None) {
            Ok(route) => route,
            Err(_) => panic!("ambiguous I2C device role in board wiring"),
        }
    }

    /// Address of the uniquely installed device with this role.
    pub const fn i2c_address(&self, device: bus_config::I2cDevice) -> Option<u8> {
        match self.i2c_route(device) {
            Some(route) => Some(route.address),
            None => None,
        }
    }

    /// Reader configuration including the attached controller, address and probe order.
    pub const fn rfid_reader(&self) -> Option<crate::sensors::RfidReader> {
        if let Some(hal) = self.hal_routes()
            && let Some(probe) = hal.reader_probe
            && let Some(route) = self.i2c_route(crate::devices::RFID)
        {
            return Some(crate::sensors::RfidReader { route, probe });
        }
        None
    }

    /// Check declared devices against the controllers provided by the adapter.
    pub(crate) const fn check_i2c_roles(&self) -> Result<(), &'static str> {
        use bus_config::I2cBus;
        if I2cBus::check_roles(self.buses.i2c).is_err() {
            return Err("ambiguous I2C device role: declare the role once per board");
        }
        if let Err(error) = I2cBus::check_addresses(self.buses.i2c) {
            return Err(error);
        }
        if let Some(routes) = self.hal_routes() {
            let buses = self.buses.i2c;
            if buses.len() > BUFFERED_I2C_CAPACITY || routes.i2c.len() > BUFFERED_I2C_CAPACITY {
                return Err("the buffered adapter can own at most two I2C controllers");
            }
            let mut i = 0;
            while i < buses.len() {
                let mut j = 0;
                while j < routes.i2c.len() && routes.i2c[j] != buses[i].instance {
                    j += 1;
                }
                if j == routes.i2c.len() {
                    return Err("declared I2C controller is unavailable in the HAL pin routing");
                }
                i += 1;
            }
            if buses.len() != routes.i2c.len() {
                return Err("a routed HAL I2C controller has no bus declaration");
            }
            if self.i2c_route(crate::devices::RFID).is_some() != routes.reader_probe.is_some() {
                return Err("RFID attachment and reset pin must be declared together");
            }
            if self.i2c_route(crate::devices::SHT4X).is_some() != routes.measurement.is_some() {
                return Err("SHT4x attachment and measurement policy must be declared together");
            }
        }
        Ok(())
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

    /// The supply switching contract follows the board wiring.
    pub const fn motor_supply(&self) -> MotorSupply {
        match self.hal_routes() {
            Some(routes) => routes.motor_supply,
            None => MotorSupply::Unswitched,
        }
    }

    /// Whether the wired motor timer accepts a direct 32-bit PWM period.
    pub const fn supports_direct_32bit_period(&self) -> bool {
        self.processor.has_32bit_timer(self.motor_timer)
    }

    /// Select the physical pin map when instantiating the HAL adapter.
    pub const fn hardware(&self) -> crate::Hardware {
        match self.routing {
            Routing::Hal(hardware, _) => hardware,
            Routing::Segment(_) => panic!("register pin map cannot supply HAL pin handles"),
        }
    }
}

#[cfg(any(full_catalogue, feature = "wiring-ac-m6-b01"))]
mod ac_m6_b01;
pub mod segment_pins;
#[cfg(any(full_catalogue, feature = "wiring-mb4", feature = "wiring-mb4a"))]
mod three_c;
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
#[cfg(any(full_catalogue, feature = "wiring-mb4"))]
pub use three_c::MB4_BOARD;
#[cfg(any(full_catalogue, feature = "wiring-mb4a"))]
pub use three_c::MB4A_BOARD;
#[cfg(any(full_catalogue, feature = "wiring-za1"))]
pub use za1_board::ZA1_BOARD;
#[cfg(any(full_catalogue, feature = "wiring-rmb1"))]
mod rmb1_board;
#[cfg(any(full_catalogue, feature = "wiring-rmb1"))]
pub use rmb1_board::RMB1_BOARD;

#[cfg(all(test, full_catalogue))]
mod tests;
