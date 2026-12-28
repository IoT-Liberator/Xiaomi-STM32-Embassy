//! The fan hardware I²C endpoint and the humidifier GPIO peer share
//! one memory model. Bus events are available only for private comparison.
use crate::trace::EepromEvent;
use cortexsim_core::{f4::I2cDevice, system::System};

// Exercise a 16-bit address pointer and immediate byte writes. This models
// neither the physical capacity nor the device's page programming time.
pub(super) struct Eeprom {
    pub(super) events: Vec<EepromEvent>,
    // The hardware I²C endpoint records the simulated time at each
    // callback. GPIO transactions have their own edge-level timing.
    pub(super) event_ns: Vec<u64>,
    bytes: Vec<u8>,
    address: u16,
    write_phase: Option<WritePhase>,
}

enum WritePhase {
    AddressHigh,
    AddressLow(u8),
    Data,
    DataWritten,
}

impl Eeprom {
    pub(super) fn filled(fill: u8) -> Self {
        Self {
            events: Vec::new(),
            event_ns: Vec::new(),
            bytes: vec![fill; 1 << 16],
            address: 0,
            write_phase: None,
        }
    }

    fn timestamp(&mut self, sys: &System) {
        let now = sys.effective_instruction_count();
        self.event_ns.push(sys.p.f4.clocks.borrow().ns(now));
    }

    pub(super) fn begin(&mut self, read: bool) {
        self.events.push(EepromEvent::Start { read });
        self.write_phase = (!read).then_some(WritePhase::AddressHigh);
    }

    pub(super) fn put(&mut self, byte: u8) {
        let Some(phase) = self.write_phase.take() else {
            return;
        };
        self.events.push(EepromEvent::Write(byte));
        self.write_phase = Some(match phase {
            WritePhase::AddressHigh => WritePhase::AddressLow(byte),
            WritePhase::AddressLow(high) => {
                self.address = u16::from_be_bytes([high, byte]);
                WritePhase::Data
            }
            WritePhase::Data | WritePhase::DataWritten => {
                self.bytes[self.address as usize] = byte;
                self.address = self.address.wrapping_add(1);
                WritePhase::DataWritten
            }
        });
    }

    pub(super) fn current(&self) -> u8 {
        self.bytes[self.address as usize]
    }

    pub(super) fn take(&mut self) -> u8 {
        let byte = self.current();
        self.events.push(EepromEvent::Read(byte));
        self.address = self.address.wrapping_add(1);
        byte
    }

    // Only the STOP of a transfer that carried data completes a write.
    pub(super) fn end(&mut self) -> bool {
        self.events.push(EepromEvent::Stop);
        matches!(self.write_phase.take(), Some(WritePhase::DataWritten))
    }
}

impl I2cDevice for Eeprom {
    fn start(&mut self, sys: &System, read: bool) -> bool {
        self.timestamp(sys);
        self.begin(read);
        true
    }

    fn write(&mut self, sys: &System, byte: u8) -> bool {
        self.timestamp(sys);
        self.put(byte);
        true
    }

    fn read(&mut self, sys: &System) -> u8 {
        self.timestamp(sys);
        self.take()
    }

    fn stop(&mut self, sys: &System) {
        self.timestamp(sys);
        self.end();
    }
}
