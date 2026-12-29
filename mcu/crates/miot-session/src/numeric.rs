use core::fmt::{self, Write};

use miio_device::{PropertyRequest, WrittenValue, parse_property_request};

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
    let result = parse_property_request(line.as_bytes())
        .ok_or(fmt::Error)
        .and_then(|request| write_result(&request, unit, protocol, &mut frame));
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
                outcome => write!(
                    frame,
                    " {siid} {aiid} {}",
                    outcome.err().unwrap_or(code::OK)
                )?,
            }
        }
        PropertyRequest::Get { ids, len } => {
            for (siid, piid) in ids.iter().copied().take(usize::from(*len)) {
                write!(frame, " {siid} {piid}")?;
                match protocol.read(unit, siid, piid) {
                    Ok(value) => {
                        write!(frame, " {} ", code::OK)?;
                        frame.value(value)?;
                    }
                    Err(status) => write!(frame, " {status}")?,
                }
            }
            protocol.read_completed(unit, &ids[..usize::from(*len)]);
        }
        PropertyRequest::Set { props, len } => {
            // A successful prefix can turn power on while dropping a trailing
            // OFF. Commit only when every status fits, using its actual width.
            let mut staged = unit.clone();
            for item in props.iter().take(usize::from(*len)) {
                let value = match item.value {
                    WrittenValue::Bool(value) => Value::Bool(value),
                    WrittenValue::Int(value) => Value::Int(value),
                    WrittenValue::Text | WrittenValue::Unsupported => Value::Unsupported,
                };
                let status = match protocol.write(&mut staged, item.siid, item.piid, value) {
                    WriteStatus::Accepted(mask) => {
                        *accepted.get_or_insert(0) |= mask;
                        code::OK
                    }
                    WriteStatus::NoHandler(_) if *len == 1 => {
                        frame.write_str(" -4006")?;
                        continue;
                    }
                    WriteStatus::Rejected(status) | WriteStatus::NoHandler(status) => status,
                };
                write!(frame, " {} {} {status}", item.siid, item.piid)?;
            }
            *unit = staged;
        }
    }
    Ok(accepted)
}
