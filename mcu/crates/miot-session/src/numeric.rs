use core::fmt::{self, Write};

use miio_device::{PropertyRequest, WrittenValue, with_property_request};

use crate::wire::Line;
use crate::{Frame, Identity, Properties, Value, code};

/// The wire status is separate from application fields affected by a SET.
pub enum WriteStatus {
    /// Accepted, with the application's field mask (possibly zero).
    Accepted(u8),
    /// Addressed status in a single request or a batch.
    Rejected(i32),
    /// A single missing setter gets a bare status. Keep its original
    /// addressed error in a batch so each item still has its own reply.
    NoHandler(i32),
}

/// Map numeric addresses to one application's typed properties. The protocol
/// selects error codes. Parsing, batch staging and formatting live here.
pub trait Numeric<A> {
    /// Read the addressed field or return its wire error.
    fn read(&self, unit: &A, siid: u16, piid: u16) -> Result<Value, i32>;

    /// Notify the appliance once all GET items fit the response.
    fn read_completed(&self, _unit: &mut A, _ids: &[(u16, u16)]) {}

    /// Apply one item to a staged copy, without I/O.
    fn write(&self, unit: &mut A, siid: u16, piid: u16, value: Value) -> WriteStatus;

    /// Only the first complete quoted value of a batch is available.
    fn write_text(&self, unit: &mut A, s: u16, p: u16, _text: &[u8]) -> WriteStatus {
        self.write(unit, s, p, Value::Unsupported)
    }

    /// None means this dialect does not recognize the action command.
    fn action(&self, _unit: &mut A, _siid: u16, _aiid: u16) -> Option<Result<(), i32>> {
        None
    }
}

impl<A: Properties> Numeric<A> for Identity {
    fn read(&self, unit: &A, siid: u16, piid: u16) -> Result<Value, i32> {
        unit.read_numeric(siid, piid)
    }

    fn read_completed(&self, unit: &mut A, ids: &[(u16, u16)]) {
        unit.read_completed(ids);
    }

    fn write(&self, unit: &mut A, siid: u16, piid: u16, value: Value) -> WriteStatus {
        match unit.write_numeric(siid, piid, value) {
            Ok(()) => WriteStatus::Accepted(0),
            Err(code::NO_HANDLER) => WriteStatus::NoHandler(code::NO_HANDLER),
            Err(status) => WriteStatus::Rejected(status),
        }
    }

    fn write_text(&self, unit: &mut A, s: u16, p: u16, text: &[u8]) -> WriteStatus {
        match unit.write_text(s, p, text) {
            // -4006 also means a stale conditional write on Service 91.
            Err(status) if s == miio_device::EXTENSION_SERVICE => WriteStatus::Rejected(status),
            Ok(()) => WriteStatus::Accepted(0),
            Err(code::NO_HANDLER) => WriteStatus::NoHandler(code::NO_HANDLER),
            Err(status) => WriteStatus::Rejected(status),
        }
    }

    fn action(&self, unit: &mut A, siid: u16, aiid: u16) -> Option<Result<(), i32>> {
        Some(unit.action(siid, aiid))
    }
}

/// Parse a complete downlink and commit only if its entire reply fits.
/// Only property requests and numeric actions have handlers. An update_fw
/// request receives command error -5001 without a handoff.
#[inline(never)]
pub fn reply<A: Clone>(line: &str, unit: &mut A, protocol: &impl Numeric<A>) -> Option<Frame> {
    // A malformed command needs the same output buffer as a successful
    // batch. Do not retain a second 512-byte line on the error path.
    let mut frame = Line::new();
    let result = with_property_request(line.as_bytes(), |request| {
        write_result(&request, unit, protocol, &mut frame)
    })
    .unwrap_or(Err(fmt::Error));
    let accepted = match result {
        Ok(mask) => mask,
        Err(_) => {
            frame.clear();
            frame.write_str("error \"command error\" -5001").ok()?;
            None
        }
    };
    Some(frame.finish_set(accepted))
}

// Keep the duplicate used for atomic SET out of the parser's stack frame.
// Write into the caller's line so only one large reply buffer stays live.
#[inline(never)]
fn write_result<A: Clone>(
    request: &PropertyRequest,
    unit: &mut A,
    protocol: &impl Numeric<A>,
    frame: &mut Line,
) -> Result<Option<u8>, fmt::Error> {
    frame.write_str("result")?;
    let mut accepted = None;
    match request {
        PropertyRequest::Action { siid, aiid } => {
            match protocol.action(unit, *siid, *aiid).ok_or(fmt::Error)? {
                Err(code::NO_HANDLER) => frame.write_str(" -4006")?,
                Err(code::UNKNOWN) => {}
                outcome => {
                    frame.address(*siid, *aiid)?;
                    frame.field(outcome.err().unwrap_or(code::OK))?;
                }
            }
        }
        PropertyRequest::Get(ids) => {
            for (siid, piid) in ids.iter().copied() {
                frame.address(siid, piid)?;
                match protocol.read(unit, siid, piid) {
                    Ok(value) => {
                        frame.field(code::OK)?;
                        frame.write_str(" ")?;
                        frame.value(value)?;
                    }
                    Err(status) => frame.field(status)?,
                }
            }
            protocol.read_completed(unit, ids);
        }
        PropertyRequest::Set { props, text } => {
            // A successful prefix can turn power on while dropping a trailing
            // OFF. Commit only when every status fits, using its actual width.
            let mut staged = unit.clone();
            for (index, item) in props.iter().enumerate() {
                let value = match item.value {
                    WrittenValue::Bool(value) => Value::Bool(value),
                    WrittenValue::Int(value) => Value::Int(value),
                    WrittenValue::Text | WrittenValue::Unsupported => Value::Unsupported,
                };
                let result = match text {
                    Some((at, data)) if usize::from(*at) == index => {
                        protocol.write_text(&mut staged, item.siid, item.piid, data)
                    }
                    _ => protocol.write(&mut staged, item.siid, item.piid, value),
                };
                let status = match result {
                    WriteStatus::Accepted(mask) => {
                        *accepted.get_or_insert(0) |= mask;
                        code::OK
                    }
                    WriteStatus::NoHandler(_) if props.len() == 1 => {
                        frame.write_str(" -4006")?;
                        continue;
                    }
                    WriteStatus::Rejected(status) | WriteStatus::NoHandler(status) => status,
                };
                frame.address(item.siid, item.piid)?;
                frame.field(status)?;
            }
            *unit = staged;
        }
    }
    Ok(accepted)
}
