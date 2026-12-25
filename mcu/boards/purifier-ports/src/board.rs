mod bus;
mod buzzer;
mod charge;
mod clocks;
mod deadline;
mod fan;
pub mod identify;
mod idle;
mod interrupts;
mod io;
mod light;
pub mod loader;
#[cfg(feature = "f412")]
pub mod receive;
pub mod start;

use embassy_stm32 as hal;
use embassy_stm32::{
    exti::{
        ExtiInput,
        TriggerEdge::{Falling, Rising},
    },
    gpio::{Input, Level, Output, OutputType, Pull, Speed},
    i2c::I2c,
    mode::Blocking,
    spi::Spi,
    time::Hertz,
    timer::{
        low_level::CountingMode,
        simple_pwm::{PwmPin, PwmPinConfig, SimplePwm},
    },
};
use embedded_io::Write;
use purifier_core::{Drive, profile::Rpm};

pub use bus::Bus;
pub use fan::emergency_stop;
pub use identify::{Kind, kind};
#[cfg(feature = "uni")]
pub use interrupts::HANDLERS;
use interrupts::{EVENTS, UartIrqs};
pub use io::Oled;
use io::{Serial, i2c_config, serial_config, spi_config};

type Line = ExtiInput<'static, Blocking>;
/// Longer than the longest line takes at 115200 Bd.
const LINE_TIME: embassy_time::Duration = embassy_time::Duration::from_millis(60);

/// Resources for one purifier. No GD32 peripheral requiring clock adaptation
/// can be reconfigured outside this crate.
pub struct Ports {
    /// OLED transfer interface. Reset remains a separate GPIO operation.
    pub oled: Oled,
    oled_rst: Output<'static>,
    rfid_rst: Output<'static>,
    miio: Serial,
    pm: Serial,
    gestures: Option<Serial>,
    storage: Bus,
    /// Apart from the storage bus on Elite and Smartmi.
    climate: Option<Bus>,
    /// Only the 3H has one for its touch key alone.
    touch: Option<Bus>,
    fan: fan::Motor,
    deadline: purifier_core::deadline::Deadline<deadline::DeadlineTimer>,
    /// Sensor supply, motor output and, on the 4 Pro, the buzzer's.
    sensor: Output<'static>,
    rail: Option<Output<'static>>,
    release: Option<Output<'static>>,
    buzzer: Option<Output<'static>>,
    light: light::Light,
    _tach: Line,
    _reserved: idle::Reserved,
    contact: Line,
    lid: Option<Line>,
    key: Line,
    /// The level of the first key while it is down.
    key_high: bool,
    other_keys: [Option<Input<'static>>; 2],
}

impl Ports {
    /// EEPROM and RFID bus.
    pub fn storage(&mut self) -> &mut Bus {
        &mut self.storage
    }

    /// Climate sensor bus, shared with storage on 4 and 4 Pro.
    pub fn climate(&mut self) -> &mut Bus {
        self.climate.as_mut().unwrap_or(&mut self.storage)
    }

    /// Bus of the touch controller of Elite and 3H.
    pub fn touch(&mut self) -> &mut Bus {
        self.touch
            .as_mut()
            .or(self.climate.as_mut())
            .unwrap_or(&mut self.storage)
    }

    /// The panel.
    pub fn oled(&mut self) -> &mut Oled {
        &mut self.oled
    }

    /// OLED reset is active low.
    pub fn oled_reset(&mut self, asserted: bool) {
        self.oled_rst.set_level(Level::from(!asserted));
    }

    /// Raw reset level. RFID controller variants differ in polarity.
    pub fn rfid_reset(&mut self, high: bool) {
        self.rfid_rst.set_level(Level::from(high));
    }

    /// Enqueue a complete MIIO transmission. The UART interrupt drains it.
    pub fn uart_write(&mut self, bytes: &[u8]) {
        // The buffer holds a whole line. With the last one gone the write cannot
        // wait. A line for which there is no room in time is left out whole.
        let start = embassy_time::Instant::now();
        while !io::sent() {
            if start.elapsed() > LINE_TIME {
                io::send();
                return;
            }
        }
        self.miio.write_all(bytes).expect("MIIO transmit");
        // The driver starts its interrupt only for an empty buffer, as it was
        // before the copy. Bytes left behind by that race go out now.
        io::send();
    }

    /// Take one buffered MIIO byte without waiting.
    pub fn uart_read(&mut self) -> Option<u8> {
        io::byte(&mut self.miio)
    }

    /// Take one buffered particulate sensor byte without waiting.
    pub fn pm_read(&mut self) -> Option<u8> {
        io::byte(&mut self.pm)
    }

    /// Send a question to the particle sensor. One is out at a time and fits the
    /// buffer, so this does not wait.
    pub fn pm_write(&mut self, bytes: &[u8; 4]) {
        let _ = self.pm.write_all(bytes);
    }

    /// Take one gesture byte on Smartmi. Other products have no such port.
    pub fn gesture_read(&mut self) -> Option<u8> {
        self.gestures.as_mut().and_then(io::byte)
    }

    /// Active-high open contacts (primary: bit 0, upper lid: bit 1).
    /// Includes short opening pulses since the previous read.
    pub fn interlocks(&self) -> u8 {
        EVENTS.contacts(
            self.contact.is_high(),
            self.lid.as_ref().is_some_and(Line::is_high),
        )
    }

    /// Active buttons in product ID order. On Elite bit 0 means the
    /// active-low touch interrupt, read the contacts via the climate bus.
    pub fn buttons(&self) -> u8 {
        EVENTS.keys([
            self.key.is_high() == self.key_high,
            self.other_keys[0].as_ref().is_some_and(Input::is_low),
            self.other_keys[1].as_ref().is_some_and(Input::is_low),
        ])
    }

    /// Outputs of the 4 and 4 Pro beside the fan. The motor output goes low
    /// only behind the fan's own stop.
    pub fn rail(&mut self, rail: bool) {
        if let Some(line) = &mut self.rail {
            line.set_level(Level::from(rail));
        }
    }

    /// Lights beside the display, percent of each channel.
    pub fn lights(&mut self, lamps: [u8; light::LAMPS]) {
        self.light.show(lamps);
    }

    /// The particle sensor runs while its line is high.
    pub fn sensor(&mut self, on: bool) {
        self.sensor.set_level(Level::from(on));
    }

    /// Supply and release of the motor. The clock comes later and goes first.
    pub fn motor(&mut self, supply: bool, release: bool) {
        self.rail(supply);
        if let Some(line) = &mut self.release {
            line.set_level(Level::from(release));
        }
    }

    /// Start a tone.
    pub fn tone(&mut self, notes: &'static [purifier_profiles::tone::Note]) {
        // It stays high from the first tone on, silent or not.
        if let Some(line) = &mut self.buzzer {
            line.set_high();
        }
        buzzer::play(notes);
    }

    /// Ionizer, or plasma and UV on Elite. An open contact, also one that was
    /// open since the last pass, keeps them off here too.
    pub fn charge(&mut self, ionizer: bool, uv: bool) {
        cortex_m::interrupt::free(|_| {
            let closed = !self.inhibited();
            charge::set(ionizer && closed, uv && closed);
        });
    }

    fn inhibited(&self) -> bool {
        EVENTS.inhibited() || self.contact.is_high() || self.lid.as_ref().is_some_and(Line::is_high)
    }

    /// Wrapping total of falling feedback edges, 15 per revolution.
    pub fn pulses(&mut self) -> u32 {
        EVENTS.pulses()
    }

    /// The main loop has done another step.
    pub fn step_done(&self) {
        deadline::alive();
    }

    /// Apply a nominal RPM without rounding to whole Hz in the caller.
    /// The EXTI stop and the task must not interleave register writes.
    // Keep this boundary callable from the linked ELF register probe.
    #[inline(never)]
    pub fn drive(&mut self, rpm: Option<Rpm>) {
        cortex_m::interrupt::free(|_| {
            let request = if self.inhibited() {
                Drive::Stop
            } else {
                rpm.map_or(Drive::Stop, Drive::Run)
            };
            if self.deadline.feed().is_err() {
                deadline::trip();
            }
            self.fan.apply(request);
        });
    }
}

/// Why the controller started, in the numbers of the original firmware: 0 power
/// or the reset pin, 1 software, 3 a watchdog. Call it once per start.
#[must_use]
pub fn take_reset_cause() -> u8 {
    const POWER: u32 = 1 << 27;
    const SOFTWARE: u32 = 1 << 28;
    const WATCHDOG: u32 = 3 << 29;
    let flags = start::reset_flags();
    if flags & WATCHDOG != 0 {
        3
    } else if flags & POWER == 0 && flags & SOFTWARE != 0 {
        1
    } else {
        0
    }
}

/// The unique ID of the controller, in address order.
#[must_use]
pub fn unique_id() -> [u8; 12] {
    const AT: usize = if cfg!(feature = "f412") {
        0x1FFF_7A10
    } else {
        0x1FFF_F7E8
    };
    // SAFETY: twelve bytes of read-only system memory from AT.
    core::array::from_fn(|i| unsafe { core::ptr::read_volatile((AT as *const u8).add(i)) })
}

/// Length and CRC-32 of the running application, as its transfer file has them:
/// the program with its padding, without the file's own checksums.
#[must_use]
pub fn program(target: slot_image::product::Target) -> (u32, u32) {
    // This loader checks a header of its own, and `91:4` names that one.
    #[cfg(feature = "f412")]
    if kind() != Kind::Meb1 {
        return loader::running_slot();
    }
    unsafe extern "C" {
        static __sidata: u32;
        static __sdata: u32;
        static __edata: u32;
    }
    let at = |symbol: *const u32| symbol as usize;
    let used = at(&raw const __sidata)
        .wrapping_add(at(&raw const __edata))
        .wrapping_sub(at(&raw const __sdata))
        .wrapping_sub(target.base() as usize);
    let len = if cfg!(feature = "f412") {
        // Up to the name of the board, the last thing in the file.
        target.payload_limit()
    } else {
        target.program_len(used)
    };
    // SAFETY: flash from the application's base to the end of its region, which
    // nothing writes while it runs.
    let bytes = unsafe { core::slice::from_raw_parts(target.base() as *const u8, len) };
    let mut crc = slot_image::Crc::new();
    crc.update(bytes);
    (len as u32, crc.finish())
}

#[cfg(feature = "f412")]
mod f412;
#[cfg(feature = "f412")]
pub use f412::init;
#[cfg(not(feature = "f412"))]
mod gd32;
#[cfg(not(feature = "f412"))]
pub use gd32::init;
