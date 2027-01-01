use core::fmt::{self, Write};

use crate::Value;

const CAPACITY: usize = miio_device::LINE_MAX + 1;

/// The port needed to send one complete frame, including its carriage return.
pub trait UartTx {
    /// Driver-specific transmission error.
    type Error;

    /// Send the complete frame in order.
    fn write_frame(&mut self, bytes: &[u8]) -> Result<(), Self::Error>;
}

/// A complete outgoing UART line, including its carriage return.
///
/// ```compile_fail
/// use core::fmt::Write;
/// fn append(frame: &mut miot_session::Frame) {
///     frame.write_str("extra\r").unwrap();
/// }
/// ```
pub struct Frame {
    line: Line,
    // Some(0) distinguishes a valid, non-persistent SET from a GET or rejection.
    accepted: Option<u8>,
}

/// Only a line under construction can be written to.
pub struct Line {
    data: [u8; CAPACITY],
    len: usize,
}

impl Default for Line {
    fn default() -> Self {
        Self::new()
    }
}

impl Line {
    /// Discard a failed reply before emitting the command error in its place.
    pub(crate) fn clear(&mut self) {
        self.len = 0;
    }

    /// Start an empty reply with one byte reserved for its terminator.
    pub const fn new() -> Self {
        Self {
            data: [0; CAPACITY],
            len: 0,
        }
    }

    /// Frame one complete reply if it fits.
    pub fn from_line(line: &str) -> Option<Frame> {
        let mut frame = Self::new();
        frame.write_str(line).ok()?;
        Some(frame.finish())
    }

    /// Seal the line. No further fields can be appended.
    #[inline(always)]
    pub fn finish(self) -> Frame {
        self.finish_set(None)
    }

    /// Seal a reply with the union of accepted fields, or None when no
    /// write was accepted. This also preserves a valid zero field mask.
    #[inline(always)]
    pub fn finish_set(mut self, accepted: Option<u8>) -> Frame {
        self.data[self.len] = b'\r';
        self.len += 1;
        Frame {
            line: self,
            accepted,
        }
    }

    /// Append an entire hex reply without another 120-byte text buffer.
    pub fn quoted_hex(&mut self, data: &[u8]) -> fmt::Result {
        let room = self
            .data
            .get_mut(self.len..miio_device::LINE_MAX)
            .ok_or(fmt::Error)?;
        self.len += miio_device::quoted_hex(data, room).ok_or(fmt::Error)?;
        Ok(())
    }

    /// One complete decimal field, using the same encoder as MIIO.
    pub fn number(&mut self, value: miio_device::Number) -> fmt::Result {
        let out = self
            .data
            .get_mut(self.len..miio_device::LINE_MAX)
            .ok_or(fmt::Error)?;
        self.len += value.encode(out).ok_or(fmt::Error)?;
        Ok(())
    }

    /// Append one space and a decimal field.
    pub fn field(&mut self, value: i32) -> fmt::Result {
        self.write_str(" ")?;
        self.number(miio_device::Number::Integer(value))
    }

    /// Append the service and property or event indices.
    pub(crate) fn address(&mut self, s: u16, p: u16) -> fmt::Result {
        self.field(s.into())?;
        self.field(p.into())
    }

    /// Append a scalar in the UART representation shared by both dialects.
    pub fn value(&mut self, value: Value) -> fmt::Result {
        match value {
            Value::Bool(value) => self.write_str(if value { "true" } else { "false" }),
            Value::Int(value) => self.number(miio_device::Number::Integer(value)),
            Value::DecimalTenths(tenths) => self.number(miio_device::Number::Tenths(tenths)),
            Value::Text(value) => {
                if value
                    .bytes()
                    .any(|byte| !byte.is_ascii_graphic() || matches!(byte, b'"' | b'\\'))
                {
                    return Err(fmt::Error);
                }
                self.write_str("\"")?;
                self.write_str(value)?;
                self.write_str("\"")
            }
            Value::Curve(record, _) => {
                let room = self
                    .data
                    .get_mut(self.len..miio_device::LINE_MAX)
                    .ok_or(fmt::Error)?;
                self.len += record.encode(room).ok_or(fmt::Error)?;
                Ok(())
            }
            Value::Identity(id) => {
                let room = self
                    .data
                    .get_mut(self.len..miio_device::LINE_MAX)
                    .ok_or(fmt::Error)?;
                self.len += id.encode(room).ok_or(fmt::Error)?;
                Ok(())
            }
            Value::Unsupported => Err(fmt::Error),
        }
    }
}

impl Frame {
    /// Build a frame with the shared wire formatter, which supplies the
    /// terminator. Keep the output in the frame that owns it.
    #[cfg(feature = "delegated")]
    pub fn write_bounded(write: impl FnOnce(&mut [u8; CAPACITY]) -> Option<usize>) -> Option<Self> {
        let mut line = Line::new();
        let size = write(&mut line.data)?;
        let (&end, body) = line.data.get(..size)?.split_last()?;
        if end != b'\r' || body.iter().any(|b| matches!(b, b'\r' | b'\n')) {
            return None;
        }
        line.len = size;
        Some(Self {
            line,
            accepted: None,
        })
    }

    /// Whether this frame acknowledges at least one successful SET.
    pub fn accepted_set(&self) -> bool {
        self.accepted.is_some()
    }

    /// Union of application field masks for accepted properties.
    pub fn field_mask(&self) -> u8 {
        self.accepted.unwrap_or(0)
    }

    /// Exact bytes to transmit.
    pub fn as_bytes(&self) -> &[u8] {
        &self.line.data[..self.line.len]
    }

    /// Hand off a complete frame to the UART adapter.
    pub fn send<T: UartTx>(&self, uart: &mut T) -> Result<(), T::Error> {
        uart.write_frame(self.as_bytes())
    }
}

impl Write for Line {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        let end = self.len + text.len();
        // The only terminator is the CR supplied by finish(), even when
        // a caller formats model identifiers or named fields directly.
        if end > miio_device::LINE_MAX || text.bytes().any(|b| matches!(b, b'\r' | b'\n')) {
            return Err(fmt::Error);
        }
        self.data[self.len..end].copy_from_slice(text.as_bytes());
        self.len = end;
        Ok(())
    }
}
