//! Physical assemblies. A provisional name identifies a wiring map while
//! the actual PCB marking remains unknown. HAL routing names the bus instances
//! and pins together; segment assemblies use the register adapter's numeric pins.
//! See mcu/boards/purifier-boards/src/lib.rs for the drivers bound to these pins.
use crate::boot::ResetCircuit;
use crate::{
    memory::Reservations,
    sensors::{ClimateSensor, GasPort},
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
macro_rules! board_catalogue {
    ($($item:item)*) => { $($item)* };
}

#[allow(unused_macros)]
macro_rules! pinout {
    (
        fan: $timer:ident, $pwm:ident, $channel:tt, $trigger:ident,
        $(
            spi {
                $spi:ident (sck: $sck:ident, mosi: $mosi:ident) pads $pads:path;
                display $panel:ident { cs: $cs:ident, dc: $dc:ident, reset: $display_reset:ident } $(pulls { cs: $pull_cs:ident, sck: $pull_sck:ident })?
                dma $dma:ident, irq $dma_irq:ident
            }
        )?
        serial {
            $(@reserved $diag:ident (tx: $dtx:ident, rx: $drx:ident) diagnostic $idle:ident,)?
            $uart:ident (tx: $radio_tx:ident, rx: $radio_rx:ident) radio pads $radio_pads:ident,
            $pm:ident (tx: $pm_tx:ident, rx: $pm_rx:ident) particle_sensor pads $pm_pads:ident {
                control: $sensor:ident initial $sensor_start:ident $sensor_order:ident,
                $(auxiliary: $sensor_aux:ident initial $aux_start:ident,)?
            },
            $($gestures:ident (tx: $gestures_tx:ident, rx: $gestures_rx:ident) $gesture_device:ident pads $gesture_pads:ident,)?
        }
        i2c {
            $($controller:ident (scl: $scl:ident, sda: $sda:ident) $mode:ident slew $slew:ident internal_pullups $pullups:literal [
                $($device:ident at $address:literal $({
                    $(reset: $rfid_reset:ident initial $rfid_start:ident probe $rfid_probe:ident $reset_order:ident)?
                    $(interrupt: $touch_key:ident)?
                })?),+ $(,)?
            ]),+ $(,)?
        }
        hal {
            buzzer: $tone_timer:ident, $tone_pin:ident, $tone_channel:literal,
            reserve($p:ident, $tone:ident) $reserved:tt,
            key_line: $key_line:ident,
            deadline: $deadline:ident, timebase: $timebase:ident,
            motor_executor: $executor:ident, motor_tick: $tick:ident,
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
                sensor_after_i2c: matches!(super::super::SensorStart::$sensor_order, super::super::SensorStart::AfterI2c),
                reader_before_display: matches!(<[super::super::ReaderStart]>::first(&[
                    $($($($(super::super::ReaderStart::$reset_order,)?)?)+)+
                ]), Some(super::super::ReaderStart::BeforeDisplay)),
                diagnostic: <[&str]>::first(&[$(stringify!($diag))?]).copied(),
                radio: RADIO,
                particles: PARTICLES,
                fan: stringify!($pwm),
                buzzer: stringify!($tone_pin),
                i2c: &[$(super::super::HostI2c {
                    instance: instance(stringify!($controller)),
                    scl: stringify!($scl),
                    sda: stringify!($sda),
                    mode: stringify!($mode),
                    slew: stringify!($slew),
                    internal_pullups: $pullups,
                    controls: &[$($(
                        $(super::super::HostI2cControl {
                            address: $address,
                            signal: "reset",
                            pin: stringify!($rfid_reset),
                        },)?
                        $(super::super::HostI2cControl {
                            address: $address,
                            signal: "IRQ",
                            pin: stringify!($touch_key),
                        },)?
                    )?)+],
                }),+],
                serial: &[
                    super::super::HostUart {
                        instance: RADIO,
                        controller: stringify!($uart),
                        pads: stringify!($radio_pads),
                        tx: stringify!($radio_tx),
                        rx: stringify!($radio_rx),
                        control: &[],
                    },
                    super::super::HostUart {
                        instance: PARTICLES,
                        controller: stringify!($pm),
                        pads: stringify!($pm_pads),
                        tx: stringify!($pm_tx),
                        rx: stringify!($pm_rx),
                        control: &[
                            ("control", stringify!($sensor)),
                            $(("auxiliary", stringify!($sensor_aux)),)?
                        ],
                    },
                    $(super::super::HostUart {
                        instance: GESTURES,
                        controller: stringify!($gestures),
                        pads: stringify!($gesture_pads),
                        tx: stringify!($gestures_tx),
                        rx: stringify!($gestures_rx),
                        control: &[],
                    },)?
                ],
                display_pulls: <[(&str, &str)]>::first(&[$($((stringify!($pull_cs), stringify!($pull_sck)))?)?]).copied(),
                display_dma_irq: <[&str]>::first(&[$(stringify!($dma_irq))?]).copied(),
                pins: &[
                    $(("diagnostic_tx", stringify!($dtx)), ("diagnostic_rx", stringify!($drx)),)?
                    $(
                        ("oled_sck", stringify!($sck)),
                        ("oled_mosi", stringify!($mosi)),
                        ("oled_cs", stringify!($cs)),
                        ("oled_dc", stringify!($dc)),
                        ("oled_rst", stringify!($display_reset)),
                    )?
                    ("miio_tx", stringify!($radio_tx)),
                    ("miio_rx", stringify!($radio_rx)),
                    ("pm_tx", stringify!($pm_tx)),
                    ("pm_rx", stringify!($pm_rx)),
                    ("sensor", stringify!($sensor)),
                    $(("sensor_aux", stringify!($sensor_aux)),)?
                    $(("gestures_tx", stringify!($gestures_tx)), ("gestures_rx", stringify!($gestures_rx)),)?
                    $($($(
                        $(("rfid_rst", stringify!($rfid_reset)),)?
                        $(("key", stringify!($touch_key)),)?
                    )?)+)+
                    $((stringify!($name), stringify!($pin))),+
                ],
                reserved_pads: host_reserved_pads!($reserved),
                key_line: super::super::KeyLine::$key_line,
                touch_irq: super::super::KeyLine::$key_line.rearm_after_read(),
                gestures: <[u8]>::first(&[$(instance(stringify!($gestures)))?]).copied(),
            };

            const RADIO: u8 = instance(stringify!($uart));
            const PARTICLES: u8 = instance(stringify!($pm));
            $(const GESTURES: u8 = instance(stringify!($gestures));)?
            pub const MOTOR_TIMER: u8 = instance(stringify!($timer));
            pub const BUSES: bus_config::Buses = bus_config::Buses {
                spi: <[bus_config::SpiPort]>::first(&[$(
                    bus_config::SpiPort::new(
                        instance(stringify!($spi)),
                        crate::devices::$panel,
                        $pads,
                    ),
                )?]).copied(),
                serial: &[
                    bus_config::UartPort::new(RADIO, crate::devices::RADIO),
                    bus_config::UartPort::new(PARTICLES, crate::devices::PARTICLES),
                    $(bus_config::UartPort::new(GESTURES, crate::devices::$gesture_device),)?
                ],
                i2c: &[
                    $(bus_config::I2cBus::$mode(
                        instance(stringify!($controller)),
                        &[$(crate::devices::bind_i2c(crate::devices::$device, $address)),+],
                    )),+
                ],
            };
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

            const LID_PIN: bool = has_role(&[$(stringify!($name)),+], b"lid");

            const ATTACHED_KEY: &[&str] = &[
                $($($($(stringify!($touch_key),)?)?)+)+
            ];

            const READER_RESETS: &[&str] = &[
                $($($($({ let _pad = stringify!($rfid_reset); crate::devices::$device.role.key() },)?)?)+)+
            ];
            const _: () = match READER_RESETS {
                [] => (),
                [device] => assert!(
                    super::super::role_is(device, b"rfid"),
                    "only the RFID attachment can claim the reader reset",
                ),
                _ => panic!("one RFID reset can be claimed"),
            };

            const MOTOR_RAIL: bool = has_role(&[$(stringify!($name)),+], b"rail");
            const MOTOR_RELEASE: bool = has_role(&[$(stringify!($name)),+], b"release");
            const _: () = assert!(!MOTOR_RELEASE || MOTOR_RAIL, "motor release requires a supply rail");
            const _: () = assert!(
                !MOTOR_RAIL || MOTOR_RELEASE || LID_PIN,
                "latched motor supply requires a grille contact",
            );

            pub const HAL: super::super::HalRoutes = super::super::HalRoutes {
                motor_supply: if MOTOR_RELEASE {
                    super::super::MotorSupply::Sequenced
                } else if MOTOR_RAIL {
                    super::super::MotorSupply::Latched
                } else {
                    super::super::MotorSupply::Unswitched
                },
                reader_probe: <[crate::sensors::RfidProbe]>::first(&[
                    $($($($(crate::sensors::RfidProbe::$rfid_probe,)?)?)+)+
                ]).copied(),
                display: <[u8]>::first(&[$(instance(stringify!($spi)))?]).copied(),
                lid: LID_PIN,
                gpio: key_gpio_count(&[$(stringify!($name)),+])
                    + (!ATTACHED_KEY.is_empty()) as u8,
                rear: has_role(&[$(stringify!($name)),+], b"rear_button"),
                touch_irq: super::super::KeyLine::$key_line.rearm_after_read(),
                shared_touch_reader: matches!(super::super::KeyLine::$key_line, super::super::KeyLine::SharedInterrupt),
                i2c: &[$(instance(stringify!($controller))),+],
                gestures: <[u8]>::first(&[$(instance(stringify!($gestures)))?]).copied(),
            };
        }
    };
}

// The segment adapter binds numeric instances directly. Derive the
// inspection and timing description from those same physical routes.
#[allow(unused_macros)]
macro_rules! segment_buses {
    ($pins:path) => {{
        use crate::devices::{PARTICLES, RADIO};
        use bus_config::{I2cBus, UartPort};
        const SERIAL: &[UartPort] = &[
            UartPort::new($pins.radio_uart.instance, RADIO),
            UartPort::new($pins.pms_uart.instance, PARTICLES),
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

/// Available key inputs and I²C controllers of the compiled HAL adapter.
#[derive(Clone, Copy)]
pub(crate) struct HalRoutes {
    motor_supply: MotorSupply,
    reader_probe: Option<crate::sensors::RfidProbe>,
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

/// Physical two-wire connection exposed for host assembly.
#[cfg(not(target_arch = "arm"))]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct HostI2c {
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
    pub controls: &'static [HostI2cControl],
}

/// Host-visible GPIO signal associated with one device on a two-wire bus.
#[cfg(not(target_arch = "arm"))]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct HostI2cControl {
    /// Seven-bit device address.
    pub address: u8,
    /// Physical signal name.
    pub signal: &'static str,
    /// Board pin wired to the signal.
    pub pin: &'static str,
}

/// Host-visible asynchronous serial route and attached control signals.
#[cfg(not(target_arch = "arm"))]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct HostUart {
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
#[cfg(not(target_arch = "arm"))]
#[allow(dead_code)]
enum SensorStart {
    BeforeI2c,
    AfterI2c,
}
#[cfg(not(target_arch = "arm"))]
#[allow(dead_code)]
enum ReaderStart {
    BeforeDisplay,
    AfterDisplayPins,
}

/// Host-only inspection of the named pins in the HAL routing declaration.
#[cfg(not(target_arch = "arm"))]
#[derive(Clone, Copy, Debug)]
pub struct HostRouting {
    /// Chip-select and clock pull settings overridden after SPI setup.
    pub display_pulls: Option<(&'static str, &'static str)>,
    /// Interrupt bound by the fitted OLED DMA, if any.
    pub display_dma_irq: Option<&'static str>,
    /// Wait for both I²C controllers before driving the particle control.
    pub sensor_after_i2c: bool,
    /// Drive RFID reset before preparing the display pins.
    pub reader_before_display: bool,
    /// Reserved pads of the unstarted diagnostic port.
    pub diagnostic: Option<&'static str>,
    /// Radio link UART.
    pub radio: u8,
    /// Particle measurement UART.
    pub particles: u8,
    /// Output pad for the motor waveform.
    pub fan: &'static str,
    /// Output pad for the buzzer waveform.
    pub buzzer: &'static str,
    /// I²C controllers and their physical pins.
    pub i2c: &'static [HostI2c],
    /// Serial controllers and their physical pins.
    pub serial: &'static [HostUart],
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
        matches!(self.hal_routes(), Some(routes) if routes.shared_touch_reader)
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
    /// Gas sensor population and probing policy.
    pub gas: Option<GasPort>,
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
    pub(crate) const fn hal_routes(&self) -> Option<HalRoutes> {
        let Routing::Hal(wiring) = self.routing else {
            return None;
        };
        match wiring {
            #[cfg(any(full_catalogue, feature = "wiring-ac-m6-b01"))]
            crate::Hardware::AcM6B01 => Some(ac_m6_b01::routes::HAL),
            #[cfg(any(full_catalogue, feature = "wiring-meb1"))]
            crate::Hardware::Meb1Board => Some(meb1_board::routes::HAL),
            #[cfg(any(full_catalogue, feature = "wiring-mb5"))]
            crate::Hardware::Mb5Board => Some(mb5_board::routes::HAL),
            #[cfg(any(full_catalogue, feature = "wiring-ac-m15-sc-b01"))]
            crate::Hardware::AcM15ScB01 => Some(ac_m15_sc_b01::routes::HAL),
            #[cfg(any(full_catalogue, feature = "wiring-za1"))]
            crate::Hardware::Za1Board => Some(za1_board::routes::HAL),
        }
    }

    /// Installed temperature and humidity IC, derived from the bus attachments.
    pub const fn climate_sensor(&self) -> Option<ClimateSensor> {
        use crate::devices::{SHT3X, SHT4X};
        if let Some(route) = self.i2c_route(SHT3X) {
            Some(ClimateSensor::Sht3x(route))
        } else if let Some(route) = self.i2c_route(SHT4X) {
            Some(ClimateSensor::Sht4x(route))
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
    fn ac_m6_b01_i2c_declaration_projects_both_buses() {
        let routes = AC_M6_B01.host_routing.unwrap();
        assert_eq!(
            routes.i2c,
            &[
                HostI2c {
                    instance: 1,
                    scl: "PB6",
                    sda: "PB7",
                    mode: "standard",
                    slew: "Medium",
                    internal_pullups: true,
                    controls: &[HostI2cControl {
                        address: 0x28,
                        signal: "reset",
                        pin: "PB8",
                    }],
                },
                HostI2c {
                    instance: 3,
                    scl: "PA8",
                    sda: "PC9",
                    mode: "standard",
                    slew: "Medium",
                    internal_pullups: true,
                    controls: &[HostI2cControl {
                        address: 0x10,
                        signal: "IRQ",
                        pin: "PC7",
                    }],
                },
            ],
        );
        assert_eq!(routes.pin("rfid_rst"), Some("PB8"));
        assert_eq!(routes.pin("key"), Some("PC7"));
        let [storage, touch] = AC_M6_B01.buses.i2c else {
            panic!("AC-M6-B01 must expose both wired I2C controllers");
        };
        assert_eq!((storage.instance, storage.hz()), (1, 100_000));
        assert_eq!((touch.instance, touch.hz()), (3, 100_000));
        fn participants(bus: &bus_config::I2cBus) -> impl Iterator<Item = (&'static str, u8)> {
            bus.devices
                .iter()
                .map(|device| (device.role.key(), device.address))
        }
        assert!(participants(storage).eq([("eeprom", 0x50), ("sht3x", 0x44), ("rfid", 0x28)]));
        assert!(participants(touch).eq([("touch", 0x10)]));
    }

    #[test]
    fn installation_supplies_the_address_without_changing_the_device_role() {
        use crate::devices::{EEPROM, RFID, SHT3X, TOUCH};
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
            I2cBus::standard(3, &[RFID, CONTROLLER]),
            I2cBus::standard(1, &[SHT3X, STORAGE]),
        ];
        let alternate = Board {
            buses: Buses {
                i2c: BUSES,
                ..AC_M6_B01.buses
            },
            ..AC_M6_B01
        };
        assert_eq!(alternate.check_i2c_roles(), Ok(()));
        assert_eq!(
            alternate.i2c_route(RFID),
            Some(bus_config::I2cRoute {
                instance: 3,
                address: 0x28
            })
        );
        assert_eq!(
            AC_M6_B01.i2c_route(RFID),
            Some(bus_config::I2cRoute {
                instance: 1,
                address: 0x28
            })
        );
        assert_eq!(alternate.i2c_address(EEPROM), Some(0x51));
        assert_eq!(alternate.i2c_address(TOUCH), Some(0x11));
        assert_eq!(AC_M6_B01.i2c_address(EEPROM), Some(0x50));
        assert_eq!(AC_M6_B01.i2c_address(TOUCH), Some(0x10));
        assert_eq!(MEB1_BOARD.i2c_address(crate::devices::CKS05T), Some(0x15));
    }

    #[test]
    fn climate_population_changes_when_only_the_attachments_change() {
        use crate::devices::{EEPROM, RFID, TOUCH};
        use bus_config::I2cBus;

        static NO_CLIMATE: Board = Board {
            buses: Buses {
                i2c: &[
                    I2cBus::standard(1, &[EEPROM, RFID]),
                    I2cBus::standard(3, &[TOUCH]),
                ],
                ..AC_M6_B01.buses
            },
            ..AC_M6_B01
        };
        assert_eq!(NO_CLIMATE.climate_sensor(), None);
        let product = crate::Product {
            board: &NO_CLIMATE,
            ..*crate::Model::Mb3.product()
        };
        assert_eq!(product.check_bindings(), Ok(()));
    }

    #[test]
    fn climate_driver_and_address_follow_the_replacement() {
        use crate::devices::{EEPROM, RFID, SHT4X, TOUCH};
        use bus_config::{I2cBus, I2cRoute};

        static REPLACEMENT: Board = Board {
            buses: Buses {
                i2c: &[
                    I2cBus::standard(1, &[EEPROM, RFID]),
                    I2cBus::standard(3, &[TOUCH, SHT4X]),
                ],
                ..AC_M6_B01.buses
            },
            ..AC_M6_B01
        };
        assert_eq!(
            REPLACEMENT.climate_sensor(),
            Some(ClimateSensor::Sht4x(I2cRoute {
                instance: 3,
                address: 0x44,
            })),
        );
        let product = crate::Product {
            board: &REPLACEMENT,
            ..*crate::Model::Mb3.product()
        };
        assert_eq!(product.check_bindings(), Ok(()));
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
    fn rejects_address_collision_on_one_controller() {
        use crate::devices::{EEPROM, RFID, SHT3X, TOUCH};
        use bus_config::I2cBus;

        const PRODUCT: &crate::Product = crate::Model::Mb3.product();
        static BOARD: Board = Board {
            buses: Buses {
                i2c: &[
                    I2cBus::standard(
                        1,
                        &[
                            EEPROM,
                            SHT3X,
                            bus_config::I2cDevice {
                                address: EEPROM.address,
                                ..RFID
                            },
                        ],
                    ),
                    I2cBus::standard(3, &[TOUCH]),
                ],
                ..AC_M6_B01.buses
            },
            ..AC_M6_B01
        };
        let product = crate::Product {
            board: &BOARD,
            ..*PRODUCT
        };
        assert_eq!(
            product.check_bindings(),
            Err("two I2C devices use the same address on one controller"),
        );
    }

    #[test]
    fn rejects_controller_without_hal_pins() {
        use crate::devices::{EEPROM, RFID, SHT3X, TOUCH};
        use bus_config::I2cBus;

        static BOARD: Board = Board {
            buses: Buses {
                i2c: &[
                    I2cBus::standard(1, &[EEPROM, SHT3X]),
                    I2cBus::standard(2, &[RFID, TOUCH]),
                ],
                ..AC_M6_B01.buses
            },
            ..AC_M6_B01
        };
        assert_eq!(
            BOARD.check_i2c_roles(),
            Err("declared I2C controller is unavailable in the HAL pin routing"),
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
