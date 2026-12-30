//! UART framing, session timing and numeric MIoT requests for appliance controllers.
//! The caller owns hardware and policy. There is no update handler.
#![no_std]
#![forbid(unsafe_code)]

mod identity;
/// Numeric command handling and transactional multi-property replies.
pub mod numeric;
/// Common handshake, polling and acknowledgement state machine.
pub mod session;
/// Fixed-capacity UART frame construction.
pub mod wire;

pub use identity::{Announcement, Identity};
pub use session::{
    Fields, FollowUpPlan, FollowUpTiming, Link, MetadataCadence, PollConfirmation, Query,
    ReportPlan, Reports, Schedule, StartupPoll,
};
pub use wire::{Frame, UartTx};

/// Status codes used by the appliance property handlers.
pub mod code {
    pub use miio_device::code::*;

    /// A compact appliance returned a bare status for a missing handler.
    pub const NO_HANDLER: i32 = -4006;
}

/// A scalar exchanged with the appliance logic.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Value {
    /// Boolean literal.
    Bool(bool),
    /// Bare signed decimal integer.
    Int(i32),
    /// Signed decimal measurement in tenths of the reported unit.
    DecimalTenths(i16),
    /// Quoted protocol keyword from the application's static vocabulary.
    Text(&'static str),
    /// Read-only metadata shared with the OLED service 91 encoder.
    Identity(miio_device::Service91Identity),
    /// Curve state and the local write epoch used for acknowledgement.
    Curve(miio_device::CurveRecord, u8),
    /// Value present but outside the supported scalar types.
    Unsupported,
}

impl Value {
    // A report acknowledges a state, including the write epoch for a
    // repeated curve request. Rolling readings have no independent trigger.
    fn same_report(self, previous: Self) -> bool {
        match (self, previous) {
            (Self::Curve(current, epoch), Self::Curve(confirmed, prior)) => {
                epoch == prior && current.same_context(confirmed)
            }
            _ => self == previous,
        }
    }
}

/// Typed property access. A successful write changes the application model only.
/// Cloning must produce independent state. A SET batch is staged until its
/// complete reply fits the radio line. Property writes must have no I/O effects.
pub trait Properties: Clone {
    /// Exact model whose settings this instance owns.
    fn model(&self) -> &'static str;

    /// Handle a complete quoted SET value when this dialect accepts one.
    fn write_text(&mut self, s: u16, p: u16, _text: &[u8]) -> Result<(), i32> {
        self.write_numeric(s, p, Value::Unsupported)
    }

    /// Apply a numeric action if this model has an action handler.
    fn action(&mut self, _siid: u16, _aiid: u16) -> Result<(), i32> {
        Err(code::NO_HANDLER)
    }

    /// Take the next pending event in protocol order.
    fn take_event(&mut self) -> Option<(u16, u16)> {
        None
    }

    /// Observe the radio's network status, independent of physical connectivity.
    fn set_cloud(&mut self, _connected: bool) {}

    /// Region supplied by the radio, either bare or tagged.
    fn set_country(&mut self, _code: &str) {}

    /// Timely response to a poll, independent of network state.
    fn downlink(&mut self, _now_ms: u64) {}

    /// Successfully encoded GET. A failed or overflowing request cannot opt in.
    fn read_completed(&mut self, _ids: &[(u16, u16)]) {}

    /// Available change reports in application-defined order.
    fn report_fields(&self) -> Fields {
        &[]
    }

    /// Select snapshots, companion fields and event ordering for this change.
    /// Returning None suppresses unsolicited traffic, including pending events.
    fn report_plan(&self, _confirmed: &Self) -> Option<ReportPlan> {
        Some(ReportPlan::changes(self.report_fields()))
    }

    /// The unsolicited value can differ from a direct read during sensor warmup.
    fn report_value(&self, siid: u16, piid: u16) -> Result<Value, i32> {
        self.read_numeric(siid, piid)
    }

    /// Read a numeric MIoT property.
    fn read_numeric(&self, _siid: u16, _piid: u16) -> Result<Value, i32> {
        Err(code::NOT_FOUND)
    }

    /// Apply a numeric MIoT setting.
    fn write_numeric(&mut self, _siid: u16, _piid: u16, _value: Value) -> Result<(), i32> {
        Err(code::UNKNOWN)
    }
}

#[cfg(test)]
mod tests;
