//! Shared Smartmi host-link logic for non-deployable appliance models.
//!
//! All responses are sealed before the UART adapter receives them.
//!
//! ```compile_fail
//! use core::fmt::Write;
//! fn append(frame: &mut smartmi_link::Frame) {
//!     frame.write_str("extra\r").unwrap();
//! }
//! ```
#![no_std]
#![forbid(unsafe_code)]

mod identity;
mod legacy;
mod numeric;
mod session;

pub use identity::Revision;
use miot_session::wire;
pub use miot_session::{Frame, UartTx, Value};
pub use session::{Fields, Link, Reports};

/// Status codes used by the appliance property handlers.
pub mod code {
    pub use miot_session::code::*;

    /// Legacy setters other than power are unavailable while the fan is off.
    pub const POWER_OFF: i32 = -6011;
}

/// Selector for the observed Smartmi product IDs.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Model {
    /// Smartmi Evaporative Humidifier 2.
    Ca4,
    /// Smartmi fan with model suffix za3.
    Za3,
    /// Smartmi fan with model suffix za4.
    Za4,
    /// Smartmi fan with model suffix za5.
    Za5,
}

impl Model {
    /// Xiaomi's exact model identifier.
    pub const fn id(self) -> &'static str {
        match self {
            Self::Ca4 => "zhimi.humidifier.ca4",
            Self::Za3 => "zhimi.fan.za3",
            Self::Za4 => "zhimi.fan.za4",
            Self::Za5 => "zhimi.fan.za5",
        }
    }

    /// Dialect selected by the full model identifier.
    pub const fn dialect(self) -> Dialect {
        match self {
            Self::Ca4 | Self::Za5 => Dialect::Numeric,
            Self::Za3 | Self::Za4 => Dialect::Legacy,
        }
    }
}

/// Property addressing and value syntax of the radio link.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Dialect {
    /// MIoT service and property IDs.
    Numeric,
    /// Legacy MiIO named properties and setters.
    Legacy,
}

/// Observed notifications with model-specific wire representations.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Event {
    /// The simulator supplied a confirmed stall. Detection is outside the link.
    FanStalled,
}

/// Typed property access. A successful write changes the application model only.
/// Cloning must produce independent state. A SET batch is staged until its
/// complete reply fits the radio line. Property writes must have no I/O effects.
pub trait Properties: Clone {
    /// Exact model whose settings this instance owns.
    fn model(&self) -> Model;

    /// Application-defined fields touched by a successful numeric SET.
    /// This also distinguishes an explicit write of the current default.
    fn numeric_mask(&self, _siid: u16, _piid: u16) -> u8 {
        0
    }

    /// Application-defined fields touched by a successful named SET.
    fn legacy_mask(&self, _name: &str) -> u8 {
        0
    }

    /// Consume an application event when the link can retain it for acknowledgement.
    fn take_event(&mut self) -> Option<Event> {
        None
    }

    /// Available change reports in application-defined order.
    fn report_fields(&self) -> Fields {
        Fields::Numeric(&[])
    }

    /// Read a numeric MIoT property.
    fn read_numeric(&self, _siid: u16, _piid: u16) -> Result<Value, i32> {
        Err(code::NOT_FOUND)
    }

    /// Apply a numeric MIoT setting.
    fn write_numeric(&mut self, _siid: u16, _piid: u16, _value: Value) -> Result<(), i32> {
        Err(code::UNKNOWN)
    }

    /// Read a named MiIO property.
    fn read_legacy(&self, _name: &str) -> Result<Value, i32> {
        Err(code::NOT_FOUND)
    }

    /// Apply a named MiIO setting.
    fn write_legacy(&mut self, _name: &str, _value: Value) -> Result<(), i32> {
        Err(code::UNKNOWN)
    }
}
