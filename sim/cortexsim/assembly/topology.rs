//! Virtual purifier topology bound to the firmware's physical declarations.
//! The revised mb5a assembly has no production target. Simulation assumptions
//! and quirks are specified alongside the assembly, never in firmware policy.
//! Product/transfer interfaces adapted from CortexSim 72932f29. See the
//! CortexSim license and notice in the scenario crate.
mod attachments;
use crate::devices::led_digits::Wires;
pub(crate) use attachments::I2cDevices;
use cortexsim_core::chip::{ChipDesc, Model, GD32F303RC, GD32F303RE, STM32F030C8, STM32F412RE};
use cortexsim_core::f0;
use purifier_profiles::boards::segment_pins::{Pin as SegmentPin, SegmentPins};
use purifier_profiles::boards::{Board as PhysicalBoard, HostRouting, Routing};
use purifier_profiles::boot::{Loader, Transfer as LoaderTransfer};
use purifier_profiles::Target;

mod declarations;
pub use declarations::{MB3, MB4, MB4A, MB5, MB5A, MEB1, PRODUCTS, RMB1, VB4, ZA1};

pub type Pin = (u8, u8);
/// Controller instance and its SCL/SDA pads.
pub type BusPins = (usize, Pin, Pin);
pub const NONE: Pin = (u8::MAX, u8::MAX);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OledBus {
    pub instance: usize,
    pub cs: Pin,
    pub clock: Pin,
    pub mosi: Pin,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UartPins {
    pub tx: Pin,
    pub rx: Pin,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TouchDevice {
    Dedicated { bus: usize, interrupt: Pin },
    SharedReader { bus: usize, interrupt: Pin },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Panel {
    None,
    Ssd1327 { dc: Pin, reset: Pin },
    Ssd1320 { dc: Pin, reset: Pin },
    Digits(Wires),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Transfer {
    Header,
    Slot,
    Padded(usize),
}

#[derive(Clone, Copy)]
pub struct Product {
    /// Model suffix: `meb1`, `mb5` and so on.
    pub id: &'static str,
    pub name: &'static str,
    pub chip: &'static ChipDesc,
    /// Installation address of the payload returned by `payload`. Native
    /// slots include their persistent header at this address.
    pub load: u32,
    /// The application's vector table.
    pub vectors: u32,
    pub transfer: Transfer,
    /// HSE frequency selected by this assembly. Zero means the model uses
    /// the internal oscillator and does not establish hardware population.
    pub hse_hz: u32,
    /// UARTs by number: MIIO link, particle sensor, gesture sensor.
    pub miio: usize,
    pub particles: usize,
    pub gestures: Option<usize>,
    /// I2C buses: EEPROM and tag reader; climate (gas, touch keys).
    pub storage: usize,
    pub climate_bus: usize,
    /// Interrupt line of the touch key controller.
    pub touch: Option<Pin>,
    pub panel: Panel,
    /// Reset of the tag reader (`NONE`: the board has no reader).
    pub reader_reset: Pin,
    pub pulses_per_rev: u32,
    pub fan_clock: Pin,
    pub fan_fg: Pin,
    /// Active-low brake input consumed by the motor model. `NONE` leaves
    /// that input unconnected in the model. This does not qualify its role
    /// on a physical board.
    pub fan_brake: Pin,
    /// Contact pads. The board declaration supplies each open level.
    pub guard: Pin,
    pub lid: Option<Pin>,
    /// Keys in the order of their IDs, on the 3C and 4 Lite the power key
    /// first: (pin, level while pressed).
    pub keys: &'static [(Pin, bool)],
    /// Optional sensor-control connection to the particle model. `NONE`
    /// means no line is attached in this topology. The electrical function
    /// and any unassigned physical lines remain subject to board evidence.
    pub particle_control: Pin,
    pub buzzer: Pin,
    /// Separate striker line for the chime model. `NONE` uses the buzzer
    /// waveform alone.
    pub strike: Pin,
    pub indicators: &'static [Pin],
    /// Synthetic power-on EEPROM marker at offset 0x20 when no state is loaded.
    pub eeprom_marker: Option<&'static [u8]>,
    /// Authoritative production board, when one is declared.
    pub board: Option<&'static PhysicalBoard>,
    /// Loader and reset handoff evidence, when available.
    pub loader: Option<&'static Loader>,
    pub touch_device: Option<TouchDevice>,
    pub oled_bus: Option<OledBus>,
    pub(crate) parts: I2cDevices,
    i2c: [Option<BusPins>; 3],
    treatment: &'static [(&'static str, Pin)],
    /// Optional physical TX/RX routes for radio, particles and gestures.
    pub uart_pins: [Option<UartPins>; 3],
    /// Inputs held at their normal operating level by the model.
    pub held: &'static [(Pin, bool)],
}

impl Product {
    /// The standalone legacy rig specifies its reference contact levels here.
    pub(crate) fn contact_levels(&self) -> purifier_profiles::boards::Contacts {
        use purifier_profiles::boards::{Contacts, OpenLevel};
        self.board.map_or(
            Contacts {
                door: OpenLevel::High,
                lid: self.lid.map(|_| OpenLevel::High),
            },
            |board| board.contacts,
        )
    }

    pub fn by_id(id: &str) -> Option<&'static Product> {
        PRODUCTS.into_iter().find(|p| p.id == id)
    }

    /// Only a fitted gas sensor answers at boot. Explicit test stimuli can
    /// populate a declared probe location without changing production wiring.
    pub fn gas_route(&self) -> Result<Option<(usize, u8)>, String> {
        use purifier_profiles::devices::{GAS_PROBE, SGP30};
        match (self.parts.route(SGP30)?, self.parts.route(GAS_PROBE)?) {
            (Some(_), Some(_)) => Err("choose one gas location per appliance".into()),
            (fitted, probe) => Ok(fitted.or(probe)),
        }
    }

    pub fn has_climate(&self) -> bool {
        use purifier_profiles::devices::{SHT3X, SHT4X};
        self.parts.contains(SHT3X) || self.parts.contains(SHT4X)
    }

    /// The I²C buses whose pins are known.
    pub fn i2c_pins(&self) -> impl Iterator<Item = BusPins> + '_ {
        self.i2c.iter().flatten().copied()
    }

    /// Physical output pads watched by air-treatment observations.
    pub fn treatment_outputs(&self) -> &'static [(&'static str, Pin)] {
        self.treatment
    }

    pub fn panel_pins(&self) -> Vec<Pin> {
        match self.panel {
            Panel::Ssd1327 { dc, reset } | Panel::Ssd1320 { dc, reset } => {
                let bus = self.oled_bus.expect("OLED SPI route");
                vec![bus.cs, bus.clock, bus.mosi, dc, reset]
            }
            Panel::Digits(wires) => wires.pins(),
            Panel::None => Vec::new(),
        }
    }

    /// Bytes placed at `load` after the native transfer checks pass.
    pub fn payload<'a>(&self, file: &'a [u8]) -> Result<&'a [u8], String> {
        // Installed slot images with a declared loader use the firmware's
        // native verifier. The mb5a reference envelope has a trailing CRC.
        if self.transfer == Transfer::Slot && self.loader.is_some() {
            let target = Target::selected(self.id).ok_or("slot target unavailable")?;
            target.verify(file).map_err(|error| format!("{error:?}"))?;
            return Ok(file);
        }
        let end = file
            .len()
            .checked_sub(4)
            .filter(|&e| e >= 16)
            .ok_or("transfer too short")?;
        if slot_image::word(file, end) != slot_image::crc(&file[..end]) {
            return Err("transfer checksum".into());
        }
        let program = match self.transfer {
            Transfer::Header => {
                let p = &file[8..end];
                (slot_image::word(file, 4) as usize == p.len()
                    && slot_image::word(file, 0) == slot_image::crc(p))
                .then_some(p)
            }
            Transfer::Slot => (slot_image::word(file, 4) as usize == end
                && slot_image::word(file, 0) == slot_image::crc(&file[8..end]))
            .then_some(&file[..end]),
            Transfer::Padded(n) => file.get(..n).filter(|p| {
                let (sum, xor) = p
                    .iter()
                    .fold((0u8, 0u8), |(s, x), &b| (s.wrapping_add(b), x ^ b));
                end == n + 2 && file[n..end] == [sum, xor]
            }),
        };
        program.ok_or_else(|| "program length or checksum".into())
    }

    /// Base address of a UART by its number.
    pub fn uart_base(&self, index: usize) -> u32 {
        let found = self.chip.periphs.iter().find(|d| matches!(d.model, Model::UsartV1 { index: i } | Model::F0(f0::Kind::Usart { index: i }) if i as usize == index));
        found.expect("a UART of the chip").base
    }
}

/// Machine-readable registry for clients which do not link this crate.
pub fn metadata_json() -> String {
    use std::fmt::Write as _;
    let mut json = String::from("{\"version\":1,\"boards\":[");
    for (i, p) in PRODUCTS.iter().enumerate() {
        assert!(p
            .id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()));
        if i != 0 {
            json.push(',');
        }
        write!(
            json,
            "{{\"name\":\"{}\",\"app_vectors\":{},\"link_uart\":{},\"pm_uart\":{}}}",
            p.id, p.vectors, p.miio, p.particles
        )
        .expect("write board metadata");
    }
    json.push_str("]}");
    json
}

#[cfg(test)]
#[path = "topology/tests.rs"]
mod tests;
