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
pub struct Frame {
    data: [u8; CAPACITY],
    len: usize,
}

impl Frame {
    pub(crate) const fn new() -> Self {
        Self {
            data: [0; CAPACITY],
            len: 0,
        }
    }

    pub(crate) fn from_line(line: &str) -> Option<Self> {
        let mut frame = Self::new();
        frame.write_str(line).ok()?;
        Some(frame.finish())
    }

    pub(crate) fn finish(mut self) -> Self {
        self.data[self.len] = b'\r';
        self.len += 1;
        self
    }

    pub(crate) fn value(&mut self, value: Value) -> fmt::Result {
        match value {
            Value::Bool(value) => write!(self, "{value}"),
            Value::Int(value) => write!(self, "{value}"),
            Value::DecimalTenths(tenths) => {
                let sign = if tenths < 0 { "-" } else { "" };
                let magnitude = tenths.unsigned_abs();
                write!(self, "{sign}{}.{}", magnitude / 10, magnitude % 10)
            }
            Value::Text(value) => {
                if value
                    .bytes()
                    .any(|byte| !byte.is_ascii_graphic() || matches!(byte, b'"' | b'\\'))
                {
                    return Err(fmt::Error);
                }
                write!(self, "\"{value}\"")
            }
            Value::Unsupported => Err(fmt::Error),
        }
    }

    pub(crate) const fn len(&self) -> usize {
        self.len
    }

    pub(crate) fn rewind(&mut self, len: usize) {
        self.len = len;
    }

    /// Exact bytes to transmit.
    pub fn as_bytes(&self) -> &[u8] {
        &self.data[..self.len]
    }

    /// Hand off a complete frame to the UART adapter.
    pub fn send<T: UartTx>(&self, uart: &mut T) -> Result<(), T::Error> {
        uart.write_frame(self.as_bytes())
    }
}

impl Write for Frame {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        let end = self.len + text.len();
        if end > miio_device::LINE_MAX {
            return Err(fmt::Error);
        }
        self.data[self.len..end].copy_from_slice(text.as_bytes());
        self.len = end;
        Ok(())
    }
}
