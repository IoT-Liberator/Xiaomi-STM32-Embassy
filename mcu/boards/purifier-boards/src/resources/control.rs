//! Control-loop handles. The executor takes the motor, its interlocks and its deadline together.
#[cfg(not(feature = "za1"))]
use crate::drivers::air_treatment;
use crate::{
    board::idle,
    drivers::{
        buzzer,
        contacts::{EVENTS, Line},
        deadline, fan, io, lights,
    },
};
/// Peripheral transfers use the blocking master through an async adapter.
pub type Bus = embassy_embedded_hal::adapter::BlockingAsync<crate::drivers::i2c::Bus>;

use embassy_stm32::gpio::{Input, Level, Output};
use embedded_io::Write;
use purifier_core::{Drive, profile::Rpm};

use crate::Oled;
use io::Serial;

/// Longer than the longest line takes at 115200 Bd.
const LINE_TIME: embassy_time::Duration = embassy_time::Duration::from_millis(60);

/// Resources for one purifier. No GD32 peripheral requiring clock adaptation
/// can be reconfigured outside this crate.
pub struct Ports {
    /// OLED transfer interface. Reset remains a separate GPIO operation.
    pub(crate) oled: Option<Oled>,
    pub(crate) motor: Option<Motor>,
    pub(crate) oled_rst: Output<'static>,
    pub(crate) rfid_rst: Output<'static>,
    pub(crate) miio: Serial,
    pub(crate) pm_rx: Option<embassy_stm32::usart::BufferedUartRx<'static>>,
    // Dropping TX floats its GPIO even on boards which only listen.
    pub(crate) _pm_tx: embassy_stm32::usart::BufferedUartTx<'static>,
    #[cfg(feature = "za1")]
    pub(crate) gestures: Serial,
    pub(crate) storage: Bus,
    #[cfg(any(feature = "meb1", feature = "za1"))]
    pub(crate) climate: Bus,
    /// Sensor supply, motor output and, on the 4 Pro, the buzzer's.
    pub(crate) sensor: Output<'static>,
    #[cfg(feature = "vb4")]
    pub(crate) buzzer_enable: Output<'static>,
    pub(crate) light: lights::Light,
    pub(crate) _reserved: idle::Reserved,
    pub(crate) key: Line,
    pub(crate) other_keys: [Option<Input<'static>>; 2],
}

/// Interrupt-task ownership of the drive, its safety inputs and its deadline.
pub struct Motor {
    pub(crate) fan: fan::Motor,
    pub(crate) deadline: crate::sup_tick::SupTick,
    #[cfg(not(feature = "za1"))]
    pub(crate) rail: Output<'static>,
    #[cfg(feature = "meb1")]
    pub(crate) release: Output<'static>,
    pub(crate) _tach: Line,
    pub(crate) contact: Line,
    pub(crate) lid: Option<Line>,
}

impl Motor {
    /// Arm or refresh only after a complete supervisor step.
    pub fn feed(&mut self) {
        if self.deadline.feed().is_err() {
            deadline::missed();
        }
    }

    /// Wait for the next supervisor compare event.
    pub async fn wait(&mut self) {
        deadline::TICK.wait().await;
    }

    /// Active-high open contacts (primary: bit 0, upper lid: bit 1).
    /// Includes short opening pulses since the previous read.
    pub fn interlocks(&self) -> u8 {
        EVENTS.contacts(
            self.contact.is_high(),
            self.lid.as_ref().is_some_and(Line::is_high),
        )
    }

    /// Outputs of the 4 and 4 Pro beside the fan. The motor output goes low
    /// only behind the fan's own stop.
    #[cfg(any(feature = "mb5", feature = "vb4"))]
    pub fn rail(&mut self, rail: bool) {
        self.rail.set_level(Level::from(rail));
    }

    /// Supply and release of the motor. The clock comes later and goes first.
    #[cfg(feature = "meb1")]
    pub fn motor(&mut self, supply: bool, release: bool) {
        self.rail.set_level(Level::from(supply));
        self.release.set_level(Level::from(release));
    }

    /// Ionizer, or plasma and UV on Elite. An open contact, also one that was
    /// open since the last pass, keeps them off here too.
    #[cfg(not(feature = "za1"))]
    pub fn air_treatment(&mut self, ionizer_or_plasma: bool, uv: bool) {
        critical_section::with(|_| {
            let closed = !self.inhibited();
            air_treatment::set(ionizer_or_plasma && closed, uv && closed);
        });
    }

    /// Compatibility spelling for callers of the board API.
    #[cfg(not(feature = "za1"))]
    pub fn charge(&mut self, ionizer: bool, uv: bool) {
        self.air_treatment(ionizer, uv);
    }

    fn inhibited(&self) -> bool {
        EVENTS.inhibited() || self.contact.is_high() || self.lid.as_ref().is_some_and(Line::is_high)
    }

    /// Wrapping total of falling feedback edges, 15 per revolution.
    pub fn pulses(&mut self) -> u32 {
        EVENTS.pulses()
    }

    /// Return the actual drive after the final contact and divider checks.
    /// The EXTI stop and the task must not interleave register writes.
    // Keep this boundary callable from the linked ELF register probe.
    #[inline(never)]
    pub fn drive(&mut self, rpm: Option<Rpm>) -> Drive<Rpm> {
        critical_section::with(|_| {
            let request = if self.inhibited() {
                Drive::Stop
            } else {
                rpm.map_or(Drive::Stop, Drive::Run)
            };
            self.fan.apply(request)
        })
    }
}

impl Ports {
    /// Transfer the motor and its pins to the supervisor once.
    pub fn take_motor(&mut self) -> Motor {
        self.motor.take().expect("motor already claimed")
    }

    /// Transfer the SPI bus and display control lines to the display task once.
    pub fn take_oled(&mut self) -> Oled {
        self.oled.take().expect("display already claimed")
    }

    /// EEPROM and RFID bus.
    pub fn storage(&mut self) -> &mut Bus {
        &mut self.storage
    }

    /// Climate sensor bus, shared with storage on 4 and 4 Pro.
    pub fn climate(&mut self) -> &mut Bus {
        #[cfg(any(feature = "meb1", feature = "za1"))]
        {
            &mut self.climate
        }
        #[cfg(any(feature = "mb5", feature = "vb4"))]
        {
            &mut self.storage
        }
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

    /// Hand the sensor RX ring to its receiver task. The control task retains TX.
    pub fn take_particle_rx(&mut self) -> embassy_stm32::usart::BufferedUartRx<'static> {
        self.pm_rx
            .take()
            .expect("particle receiver already claimed")
    }

    /// Send a question to the particle sensor. One is out at a time and fits the
    /// buffer, so this does not wait.
    #[cfg(any(feature = "mb5", feature = "vb4"))]
    pub fn pm_write(&mut self, bytes: &[u8; 4]) {
        let _ = self._pm_tx.write_all(bytes);
    }

    /// Take one gesture byte on Smartmi. Other products have no such port.
    pub fn gesture_read(&mut self) -> Option<u8> {
        #[cfg(feature = "za1")]
        {
            io::byte(&mut self.gestures)
        }
        #[cfg(not(feature = "za1"))]
        {
            None
        }
    }

    /// Active buttons in product ID order. On Elite bit 0 means the
    /// active-low touch interrupt, read the contacts via the climate bus.
    pub fn buttons(&self) -> u8 {
        EVENTS.keys([
            self.key.is_high() == cfg!(feature = "za1"),
            self.other_keys[0].as_ref().is_some_and(Input::is_low),
            self.other_keys[1].as_ref().is_some_and(Input::is_low),
        ])
    }

    /// Lights beside the display, percent of each channel.
    pub fn lights(&mut self, lamps: [u8; lights::LAMPS]) {
        self.light.show(lamps);
    }

    /// The particle sensor runs while its line is high.
    pub fn sensor(&mut self, on: bool) {
        self.sensor.set_level(Level::from(on));
    }

    /// Start a tone.
    pub fn tone(&mut self, notes: &'static [purifier_profiles::tone::Note]) {
        // It stays high from the first tone on, silent or not.
        #[cfg(feature = "vb4")]
        self.buzzer_enable.set_high();
        buzzer::play(notes);
    }
}
