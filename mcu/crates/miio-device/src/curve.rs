//! Compact state shared by the two Service 91 encoders. Keeping the fields
//! typed avoids storing sixteen optional 32-bit integers in a numeric value.
use crate::{CURVE_FIELDS, text::Writer, wire_value::write_csv};

/// Revision, gamma in hundredths, offset and cap for one mode.
pub type CurveSlot = (u16, u16, i8, u8);

/// Curve context followed by the rolling measurements of 91:30.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CurveRecord {
    /// Power request.
    pub power: bool,
    /// MIIO mode number.
    pub mode: u8,
    /// Conditional command generation.
    pub generation: u16,
    /// Last change cause.
    pub cause: u8,
    /// Whether calibration is ready.
    pub active: bool,
    /// Auto parameters.
    pub auto: CurveSlot,
    /// Sleep parameters.
    pub sleep: CurveSlot,
    /// PM2.5 in tenths, target and command in RPM until wire conversion.
    pub running: (Option<u16>, u16, u16),
}

impl CurveRecord {
    /// Ignore only the rolling mean, target and ramp command when
    /// deciding whether 91:30 needs a new context report.
    #[must_use]
    pub fn same_context(mut self, previous: Self) -> bool {
        self.running = previous.running;
        self == previous
    }

    /// Ordered values for the original OLED encoder and the polled UART.
    #[must_use]
    pub fn fields(self) -> [Option<i32>; CURVE_FIELDS] {
        let slot = |(rev, gamma, offset, cap): CurveSlot| {
            [rev.into(), gamma.into(), i32::from(offset), cap.into()]
        };
        let [auto_revision, auto_gamma, auto_offset, auto_cap] = slot(self.auto);
        let [sleep_revision, sleep_gamma, sleep_offset, sleep_cap] = slot(self.sleep);
        [
            Some(self.power.into()),
            Some(self.mode.into()),
            Some(self.generation.into()),
            Some(self.cause.into()),
            Some(self.active.into()),
            Some(auto_revision),
            Some(auto_gamma),
            Some(auto_offset),
            Some(auto_cap),
            Some(sleep_revision),
            Some(sleep_gamma),
            Some(sleep_offset),
            Some(sleep_cap),
            self.running.0.map(i32::from),
            Some(self.running.1.into()),
            Some(self.running.2.into()),
        ]
    }
    /// Write one complete quoted value. A short buffer fails the entire line.
    #[must_use]
    pub fn encode(self, out: &mut [u8]) -> Option<usize> {
        let mut writer = Writer::new(out);
        write_csv(&mut writer, &self.fields()).ok()?;
        Some(writer.len())
    }
}
