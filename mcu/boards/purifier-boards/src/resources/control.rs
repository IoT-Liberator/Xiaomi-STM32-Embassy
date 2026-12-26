//! I/O borrowed by the control loop between motor and display updates.
use super::{Bus, Ports};
use crate::drivers::{buzzer, contacts::EVENTS, io, lights};
use embassy_stm32::gpio::{Input, Level};
use embedded_io::Write;

/// Longer than the longest line takes at 115200 Bd.
const LINE_TIME: embassy_time::Duration = embassy_time::Duration::from_millis(60);

impl Ports {
    /// EEPROM and RFID bus.
    pub fn storage(&mut self) -> &mut Bus {
        &mut self.storage.handle
    }

    /// Climate sensor bus, shared with storage on 4 and 4 Pro.
    pub fn climate(&mut self) -> &mut Bus {
        #[cfg(any(feature = "meb1", feature = "za1"))]
        {
            &mut self.climate
        }
        #[cfg(any(feature = "mb5", feature = "vb4"))]
        {
            &mut self.storage.handle
        }
    }

    /// OLED reset is active low.
    pub fn oled_reset(&mut self, asserted: bool) {
        self.oled_rst.handle.set_level(Level::from(!asserted));
    }

    /// Raw reset level. RFID controller variants differ in polarity.
    pub fn rfid_reset(&mut self, high: bool) {
        self.rfid_rst.handle.set_level(Level::from(high));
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
        self.miio.handle.write_all(bytes).expect("MIIO transmit");
        // The driver starts its interrupt only for an empty buffer, as it was
        // before the copy. Bytes left behind by that race go out now.
        io::send();
    }

    /// Take one buffered MIIO byte without waiting.
    pub fn uart_read(&mut self) -> Option<u8> {
        io::byte(&mut self.miio.handle)
    }

    /// Send a question to the particle sensor. One is out at a time and fits the
    /// buffer, so this does not wait.
    #[cfg(any(feature = "mb5", feature = "vb4"))]
    pub fn pm_write(&mut self, bytes: &[u8; 4]) {
        let _ = self.pm_tx.handle.write_all(bytes);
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
        self.sensor.handle.set_level(Level::from(on));
    }

    /// Start a tone.
    pub fn tone(&mut self, notes: &'static [purifier_profiles::tone::Note]) {
        // It stays high from the first tone on, silent or not.
        #[cfg(feature = "vb4")]
        self.buzzer_enable.set_high();
        buzzer::play(notes);
    }
}
