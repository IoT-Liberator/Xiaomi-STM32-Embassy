//! Bind declared board routes and fitted components to virtual devices.
use super::*;

use purifier_profiles::{
    boards::{KeyLine, UartConnection},
    catalogue::Ui,
};

mod fixture;
mod registry;
#[cfg(test)]
mod tests;

pub use fixture::MB5A;
use fixture::{eeprom_marker, fixture_brake};
pub use registry::{MB3, MB4, MB4A, MB5, MEB1, PRODUCTS, RMB1, VB4, ZA1};

const fn port_pad(name: &str) -> Pin {
    match name.as_bytes() {
        [b'P', port @ b'A'..=b'F', pad @ b'0'..=b'9'] => (*port - b'A', *pad - b'0'),
        [b'P', port @ b'A'..=b'F', b'1', pad @ b'0'..=b'5'] => (*port - b'A', 10 + *pad - b'0'),
        _ => panic!("expected a GPIO pad in the board's HAL routing"),
    }
}

const fn optional_pin(routing: Schematic, role: &str) -> Option<Pin> {
    match routing.pin(role) {
        Some(name) => Some(port_pad(name)),
        None => None,
    }
}

const fn pin(routing: Schematic, role: &str) -> Pin {
    optional_pin(routing, role).expect("required GPIO role missing")
}

const fn segment_pin(pin: SegmentPin) -> Pin {
    match pin {
        SegmentPin::Pa(pad) => (0, pad),
        SegmentPin::Pb(pad) => (1, pad),
        SegmentPin::Pc(pad) => (2, pad),
        SegmentPin::Pf(pad) => (5, pad),
    }
}

const fn chip(board: &PhysicalBoard) -> &'static ChipDesc {
    match board.processor.family.as_bytes() {
        b"STM32F412" => &STM32F412RE,
        b"STM32F030" => &STM32F030C8,
        b"GD32F30x" => {
            // The RC/RE compatibility model follows the silicon bank, even
            // when a loader or a retained word reserves part of that bank.
            let cpu = board.processor;
            match processors::memory::Bank::sram_at(cpu.memory, cpu.startup_sram_base).len {
                49_152 => &GD32F303RC,
                65_536 => &GD32F303RE,
                _ => panic!("unsupported GD32 compatibility profile"),
            }
        }
        _ => panic!("no simulator mapping for this processor family"),
    }
}

const fn transfer(loader: &Loader) -> Transfer {
    match loader.transfer() {
        LoaderTransfer::Slot => Transfer::Slot,
        LoaderTransfer::LengthPrefixed => Transfer::Header,
        LoaderTransfer::Padded => Transfer::Padded(loader.application.len as usize),
    }
}

const fn i2c(routing: Schematic) -> [Option<BusPins>; 3] {
    let mut connections = [None; 3];
    let mut i = 0;
    while i < routing.i2c.len() {
        let wire = routing.i2c[i];
        connections[i] = Some((
            wire.instance as usize,
            port_pad(wire.scl),
            port_pad(wire.sda),
        ));
        i += 1;
    }
    connections
}

// The host projection carries the pads alongside the UART controller number.
const fn uart(routing: Schematic, instance: u8) -> UartConnection {
    let mut i = 0;
    while i < routing.serial.len() {
        let wire = routing.serial[i];
        if wire.instance == instance {
            return wire;
        }
        i += 1;
    }
    panic!("declared UART has no host pad attachment")
}

const fn uart_pins(wire: UartConnection) -> UartPins {
    UartPins {
        tx: port_pad(wire.tx),
        rx: port_pad(wire.rx),
    }
}

const fn particle_control(wire: UartConnection) -> Pin {
    let mut i = 0;
    while i < wire.control.len() {
        let (role, pad) = wire.control[i];
        if matches!(role.as_bytes(), b"control") {
            return port_pad(pad);
        }
        i += 1;
    }
    panic!("particle UART has no control pin attachment")
}

// These storage bounds belong to the virtual assembly fixture. They make
// no claim about how many inputs or outputs a physical board can route.
pub(super) struct Outputs {
    keys: [(Pin, bool); 3],
    key_count: usize,
    indicators: [Pin; 5],
    indicator_count: usize,
    treatment: [(&'static str, Pin); 3],
    treatment_count: usize,
    held: [(Pin, bool); 1],
    held_count: usize,
}

impl Outputs {
    pub(super) const fn new(source: &purifier_profiles::Product) -> Self {
        let mut out = Self {
            keys: [(NONE, false); 3],
            key_count: 0,
            indicators: [NONE; 5],
            indicator_count: 0,
            treatment: [("", NONE); 3],
            treatment_count: 0,
            held: [(NONE, false); 1],
            held_count: 0,
        };
        match source.board.routing {
            Routing::Segment(pins) => {
                let keys = segment_switches(pins);
                out.keys = [keys[0], keys[1], (NONE, false)];
                out.key_count = keys.len();
                if let Some(pad) = pins.normal_boot_high {
                    out.held = [(segment_pin(pad), true)];
                    out.held_count = 1;
                }
            }
            Routing::Hal(..) => {
                let routing = source.board.schematic().expect("HAL topology");
                let primary = routing.key_line;
                let auxiliary_active_high = KeyLine::AUXILIARY_GPIO.asserted(true);
                let roles = [
                    ("rear_button", auxiliary_active_high),
                    ("key", primary.asserted(true)),
                    ("key2", auxiliary_active_high),
                    ("key3", auxiliary_active_high),
                ];
                let mut i = 0;
                while i < roles.len() {
                    let (role, active_high) = roles[i];
                    let gpio =
                        i != 1 || matches!(primary, KeyLine::ActiveLow | KeyLine::ActiveHigh);
                    if gpio {
                        if let Some(pad) = optional_pin(routing, role) {
                            assert!(
                                out.key_count < out.keys.len(),
                                "virtual assembly supports at most three GPIO keys"
                            );
                            out.keys[out.key_count] = (pad, active_high);
                            out.key_count += 1;
                        }
                    }
                    i += 1;
                }
                let banks = source.board.indicators;
                let mut bank = 0;
                while bank < banks.len() {
                    let pads = banks[bank].outputs;
                    let mut i = 0;
                    while i < pads.len() {
                        assert!(
                            out.indicator_count < out.indicators.len(),
                            "virtual assembly supports at most five indicator outputs"
                        );
                        out.indicators[out.indicator_count] = port_pad(pads[i].pin);
                        out.indicator_count += 1;
                        i += 1;
                    }
                    bank += 1;
                }
                let stages = source.treatment;
                let treatment = [
                    ("plasma", stages.plasma),
                    ("uv", stages.uv),
                    ("ionizer", stages.ionizer),
                ];
                let mut i = 0;
                while i < treatment.len() {
                    let (role, present) = treatment[i];
                    if present {
                        out.treatment[out.treatment_count] = (role, pin(routing, role));
                        out.treatment_count += 1;
                    }
                    i += 1;
                }
            }
        }
        out
    }
}

const fn buffered(
    source: &'static purifier_profiles::Product,
    outputs: &'static Outputs,
) -> Product {
    let wiring = source.board;
    let loader = source.loader;
    let routing = wiring.schematic().expect("HAL topology");
    use purifier_profiles::devices::{CKS05T, TOUCH};
    let radio = uart(routing, routing.radio);
    let particles = uart(routing, routing.particles);
    let gestures = match routing.gestures {
        Some(instance) => Some(uart(routing, instance)),
        None => None,
    };
    let touch_device = if matches!(routing.key_line, KeyLine::DedicatedRising) {
        Some(TouchDevice::Dedicated {
            bus: wiring
                .i2c_route(TOUCH)
                .expect("IRQ touch I²C route")
                .instance as usize,
            interrupt: pin(routing, "key"),
        })
    } else if matches!(routing.key_line, KeyLine::SharedFalling) {
        Some(TouchDevice::SharedReader {
            bus: wiring.i2c_route(CKS05T).expect("CKS05T I²C route").instance as usize,
            interrupt: pin(routing, "key"),
        })
    } else {
        None
    };
    let (panel, oled_bus) = match source.ui {
        Ui::None => (Panel::None, None),
        Ui::Oled(_) => {
            let display = wiring.buses.spi.expect("OLED SPI route");
            let dc = pin(routing, "oled_dc");
            let reset = pin(routing, "oled_rst");
            let panel = match display.device.name.as_bytes() {
                b"SSD1327" => Panel::Ssd1327 { dc, reset },
                b"SSD1320" => Panel::Ssd1320 { dc, reset },
                _ => panic!("unsupported virtual OLED controller"),
            };
            (
                panel,
                Some(OledBus {
                    instance: display.instance as usize,
                    cs: pin(routing, "oled_cs"),
                    clock: pin(routing, "oled_sck"),
                    mosi: pin(routing, "oled_mosi"),
                }),
            )
        }
        Ui::Segmented { .. } => panic!("no HAL adapter for segmented panel"),
    };
    Product {
        id: source.identity.id,
        name: source.identity.name,
        chip: chip(wiring),
        load: loader.application.start,
        vectors: loader.application.start + loader.header_bytes(),
        transfer: transfer(loader),
        hse_hz: wiring.crystal_hz(),
        miio: radio.instance as usize,
        particles: particles.instance as usize,
        gestures: match gestures {
            Some(wire) => Some(wire.instance as usize),
            None => None,
        },
        panel,
        reader_reset: match optional_pin(routing, "rfid_rst") {
            Some(reset) => reset,
            None => NONE,
        },
        pulses_per_rev: source.drive.pulses_per_rev(),
        fan_clock: port_pad(routing.fan),
        fan_fg: pin(routing, "tach"),
        fan_brake: fixture_brake(wiring),
        guard: pin(routing, "contact"),
        lid: optional_pin(routing, "lid"),
        keys: outputs.keys.split_at(outputs.key_count).0,
        particle_control: particle_control(particles),
        buzzer: port_pad(routing.buzzer),
        strike: match optional_pin(routing, "strike") {
            Some(pad) => pad,
            None => NONE,
        },
        indicators: outputs.indicators.split_at(outputs.indicator_count).0,
        eeprom_marker: eeprom_marker(source.storage),
        treatment: outputs.treatment.split_at(outputs.treatment_count).0,
        held: &[],
        parts: I2cDevices::resolve(wiring.buses.i2c),
        board: Some(wiring),
        loader: Some(loader),
        touch_device,
        oled_bus,
        i2c: i2c(routing),
        uart_pins: [
            Some(uart_pins(radio)),
            Some(uart_pins(particles)),
            match gestures {
                Some(wire) => Some(uart_pins(wire)),
                None => None,
            },
        ],
    }
}

const fn segment_switches(pins: &SegmentPins) -> [(Pin, bool); 2] {
    [
        (segment_pin(pins.keys[0]), false),
        (segment_pin(pins.keys[1]), false),
    ]
}

const fn to_uart(tx: SegmentPin, rx: SegmentPin) -> UartPins {
    UartPins {
        tx: segment_pin(tx),
        rx: segment_pin(rx),
    }
}

const fn polled(
    source: &'static purifier_profiles::Product,
    outputs: &'static Outputs,
    pins: &SegmentPins,
) -> Product {
    let wiring = source.board;
    let loader = source.loader;
    let panel = match source.ui {
        Ui::None => Panel::None,
        Ui::Segmented { .. } => {
            let panel = pins.panel.expect("segment panel route");
            let clock = segment_pin(panel.clock);
            let data = segment_pin(panel.data);
            Panel::Digits(match panel.strobe {
                Some(pad) => Wires::Three {
                    clock,
                    data,
                    strobe: segment_pin(pad),
                },
                None => Wires::Two { clock, data },
            })
        }
        Ui::Oled(_) => panic!("no polling adapter for OLED"),
    };
    let mut buses = [None; 3];
    let mut i = 0;
    while i < pins.i2c.len() {
        let bus = pins.i2c[i];
        buses[i] = Some((
            bus.instance as usize,
            segment_pin(bus.scl),
            segment_pin(bus.sda),
        ));
        i += 1;
    }
    Product {
        id: source.identity.id,
        name: source.identity.name,
        chip: chip(wiring),
        load: loader.application.start,
        vectors: loader.application.start + loader.header_bytes(),
        transfer: transfer(loader),
        hse_hz: wiring.crystal_hz(),
        miio: pins.radio_uart.instance as usize,
        particles: pins.particles.uart.instance as usize,
        gestures: None,
        panel,
        reader_reset: NONE,
        pulses_per_rev: source.drive.pulses_per_rev(),
        fan_clock: segment_pin(pins.motor.drive.pin),
        fan_fg: segment_pin(pins.motor.feedback),
        fan_brake: fixture_brake(wiring),
        guard: segment_pin(pins.door.pin),
        lid: None,
        keys: outputs.keys.split_at(outputs.key_count).0,
        particle_control: match pins.particles.control {
            Some(pad) => segment_pin(pad),
            None => NONE,
        },
        buzzer: segment_pin(pins.buzzer.pin),
        strike: NONE,
        indicators: &[],
        eeprom_marker: None,
        treatment: &[],
        held: outputs.held.split_at(outputs.held_count).0,
        parts: I2cDevices::resolve(wiring.buses.i2c),
        board: Some(wiring),
        loader: Some(loader),
        touch_device: None,
        oled_bus: None,
        i2c: buses,
        uart_pins: [
            Some(to_uart(pins.radio_uart.tx, pins.radio_uart.rx)),
            Some(to_uart(pins.particles.uart.tx, pins.particles.uart.rx)),
            None,
        ],
    }
}

pub(super) const fn resolve(
    source: &'static purifier_profiles::Product,
    outputs: &'static Outputs,
) -> Product {
    // Validate the same active routes even for a host-only synthetic assembly.
    // Hardware expectations remain independent in wiring_reference.
    let Ok(resources) = source.resolve_resources() else {
        panic!("incompatible virtual board resource claims");
    };
    match (
        source.board.routing,
        resources.buffered(),
        resources.segment(),
    ) {
        (Routing::Hal(..), Some(_), None) => buffered(source, outputs),
        (Routing::Segment(pins), None, Some(_)) => polled(source, outputs, pins),
        _ => panic!("missing board resource plan"),
    }
}
