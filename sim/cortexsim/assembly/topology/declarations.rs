//! Bind declared board routes and fitted components to virtual devices.
use super::*;

use purifier_profiles::{boards::KeyLine, catalogue::Ui};

mod fixture;
mod registry;
#[cfg(test)]
mod tests;

pub use fixture::MB5A;
use fixture::{eeprom_marker, fixture_bare_country, fixture_brake};
pub use registry::{MB3, MB4, MB4A, MB5, MEB1, PRODUCTS, RMB1, VB4, ZA1};

const fn port_pad(name: &str) -> Pin {
    match name.as_bytes() {
        [b'P', port @ b'A'..=b'F', pad @ b'0'..=b'9'] => (*port - b'A', *pad - b'0'),
        [b'P', port @ b'A'..=b'F', b'1', pad @ b'0'..=b'5'] => (*port - b'A', 10 + *pad - b'0'),
        _ => panic!("expected a GPIO pad in the board's HAL routing"),
    }
}

const fn optional_pin(routing: HostRouting, role: &str) -> Option<Pin> {
    match routing.pin(role) {
        Some(name) => Some(port_pad(name)),
        None => None,
    }
}

const fn pin(routing: HostRouting, role: &str) -> Pin {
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

const fn climate(board: &PhysicalBoard) -> Option<Climate> {
    match board.climate {
        Some(FittedClimate::Periodic) => Some(Climate::Sht3x),
        Some(FittedClimate::MilliUnits | FittedClimate::WholePercent) => Some(Climate::Sht4x),
        None => None,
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

const fn i2c(routing: HostRouting, role: &str, scl: &str, sda: &str) -> Option<BusPins> {
    match routing.bus(role) {
        Some(bus) => Some((bus as usize, pin(routing, scl), pin(routing, sda))),
        None => None,
    }
}

const fn uart(routing: HostRouting, tx: &str, rx: &str) -> UartPins {
    UartPins {
        tx: pin(routing, tx),
        rx: pin(routing, rx),
    }
}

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
            Routing::Hal(_) => {
                let routing = source.board.host_routing.expect("HAL topology");
                let primary = routing.key_line;
                let roles = [
                    ("rear_button", false),
                    ("key", primary.asserted(true)),
                    ("key2", false),
                    ("key3", false),
                ];
                let mut i = 0;
                while i < roles.len() {
                    let (role, active_high) = roles[i];
                    let gpio =
                        i != 1 || matches!(primary, KeyLine::ActiveLow | KeyLine::ActiveHigh);
                    if gpio {
                        if let Some(pad) = optional_pin(routing, role) {
                            out.keys[out.key_count] = (pad, active_high);
                            out.key_count += 1;
                        }
                    }
                    i += 1;
                }
                // The board names the older RGB channels by colour.
                let lamp_roles = [
                    "air_light_1",
                    "air_light_2",
                    "air_light_3",
                    "key_light_1",
                    "key_light_2",
                    "green",
                    "orange",
                    "red",
                ];
                let mut i = 0;
                while i < lamp_roles.len() {
                    if let Some(pad) = optional_pin(routing, lamp_roles[i]) {
                        out.indicators[out.indicator_count] = pad;
                        out.indicator_count += 1;
                    }
                    i += 1;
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
    let routing = wiring.host_routing.expect("HAL topology");
    let storage = routing.bus("storage").expect("storage I²C route") as usize;
    let climate_bus = match routing.bus("climate") {
        Some(instance) => instance as usize,
        None => storage,
    };
    let touch_device = if matches!(routing.key_line, KeyLine::DedicatedInterrupt) {
        Some(TouchDevice::Dedicated {
            bus: routing.bus("touch").expect("dedicated touch I²C route") as usize,
            interrupt: pin(routing, "key"),
        })
    } else if matches!(routing.key_line, KeyLine::SharedInterrupt) {
        Some(TouchDevice::SharedReader {
            bus: climate_bus,
            interrupt: pin(routing, "key"),
        })
    } else {
        None
    };
    let touch = match touch_device {
        Some(
            TouchDevice::Dedicated { interrupt, .. } | TouchDevice::SharedReader { interrupt, .. },
        ) => Some(interrupt),
        None => None,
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
        miio: routing.radio as usize,
        particles: routing.particles as usize,
        gestures: match routing.gestures {
            Some(port) => Some(port as usize),
            None => None,
        },
        storage,
        climate_bus,
        climate: climate(wiring),
        // An optional footprint on Elite is probed but empty in the reference assembly.
        gas: matches!(wiring.gas, Some(GasPort::Fitted)),
        touch,
        panel,
        reader_reset: pin(routing, "rfid_rst"),
        fan_clock: port_pad(routing.fan),
        fan_fg: pin(routing, "tach"),
        fan_brake: fixture_brake(wiring),
        guard: pin(routing, "contact"),
        lid: optional_pin(routing, "lid"),
        keys: outputs.keys.split_at(outputs.key_count).0,
        particle_control: pin(routing, "sensor"),
        buzzer: port_pad(routing.buzzer),
        strike: match optional_pin(routing, "strike") {
            Some(pad) => pad,
            None => NONE,
        },
        bare_country: false,
        indicators: outputs.indicators.split_at(outputs.indicator_count).0,
        eeprom_marker: eeprom_marker(source.storage),
        treatment: outputs.treatment.split_at(outputs.treatment_count).0,
        held: &[],
        parts: I2cDevices::resolve(wiring.buses.i2c),
        board: Some(wiring),
        loader: Some(loader),
        touch_device,
        oled_bus,
        i2c: [
            i2c(routing, "storage", "storage_scl", "storage_sda"),
            i2c(routing, "climate", "climate_scl", "climate_sda"),
            i2c(routing, "touch", "touch_scl", "touch_sda"),
        ],
        uart_pins: [
            Some(uart(routing, "miio_tx", "miio_rx")),
            Some(uart(routing, "pm_tx", "pm_rx")),
            if routing.gestures.is_some() {
                Some(uart(routing, "gestures_tx", "gestures_rx"))
            } else {
                None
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
    let storage = match pins.eeprom.peripheral {
        Some((instance, _)) => instance as usize,
        None => panic!("segment storage I²C route"),
    };
    let climate_wires = match pins.climate {
        Some(bus) => Some((
            bus.instance as usize,
            segment_pin(bus.scl),
            segment_pin(bus.sda),
        )),
        None => None,
    };
    Product {
        id: source.identity.id,
        name: source.identity.name,
        chip: chip(wiring),
        load: loader.application.start,
        vectors: loader.application.start + loader.header_bytes(),
        transfer: transfer(loader),
        hse_hz: wiring.crystal_hz(),
        miio: pins.radio_uart.instance as usize,
        particles: pins.pms_uart.instance as usize,
        gestures: None,
        storage,
        climate_bus: match pins.climate {
            Some(bus) => bus.instance as usize,
            None => storage,
        },
        climate: climate(wiring),
        gas: false,
        touch: None,
        panel,
        reader_reset: NONE,
        fan_clock: segment_pin(pins.fan_clock.pin),
        fan_fg: segment_pin(pins.fg),
        // Reference model drives braking from the 3C's observed low line.
        // Firmware records it as held-low and does not infer a brake contract.
        fan_brake: match pins.held_low {
            Some(pad) => segment_pin(pad),
            None => NONE,
        },
        guard: segment_pin(pins.door),
        lid: None,
        keys: outputs.keys.split_at(outputs.key_count).0,
        particle_control: match pins.particle_enable {
            Some(pad) => segment_pin(pad),
            None => NONE,
        },
        buzzer: segment_pin(pins.buzzer.pin),
        strike: NONE,
        bare_country: fixture_bare_country(source),
        indicators: &[],
        eeprom_marker: None,
        treatment: &[],
        held: outputs.held.split_at(outputs.held_count).0,
        parts: I2cDevices::resolve(wiring.buses.i2c),
        board: Some(wiring),
        loader: Some(loader),
        touch_device: None,
        oled_bus: None,
        i2c: [
            Some((
                storage,
                segment_pin(pins.eeprom.scl),
                segment_pin(pins.eeprom.sda),
            )),
            climate_wires,
            None,
        ],
        uart_pins: [
            Some(to_uart(pins.radio_uart.tx, pins.radio_uart.rx)),
            Some(to_uart(pins.pms_uart.tx, pins.pms_uart.rx)),
            None,
        ],
    }
}

pub(super) const fn resolve(
    source: &'static purifier_profiles::Product,
    outputs: &'static Outputs,
) -> Product {
    match source.board.routing {
        Routing::Hal(_) => buffered(source, outputs),
        Routing::Segment(pins) => polled(source, outputs, pins),
    }
}
