use core::fmt::{self, Write};

use miio_device::{PropertyRequest, WrittenValue, parse_property_request};

use crate::wire::Line;
use crate::{Frame, Properties, Value, code};

/// Only properties and numeric actions have handlers. In particular every
/// update_fw request receives command error -5001 without a handoff.
pub(crate) fn reply(line: &str, properties: &mut impl Properties) -> Option<Frame> {
    let request = parse_property_request(line.as_bytes());
    request
        .and_then(|request| result(request, properties).ok())
        .or_else(|| Line::from_line("error \"command error\" -5001"))
}

fn result(request: PropertyRequest, properties: &mut impl Properties) -> Result<Frame, fmt::Error> {
    let mut frame = Line::new();
    frame.write_str("result")?;
    match request {
        PropertyRequest::Action { siid, aiid } => match properties.action(siid, aiid) {
            Err(code::NO_HANDLER) => frame.write_str(" -4006")?,
            Err(code::UNKNOWN) => {}
            outcome => write!(
                frame,
                " {siid} {aiid} {}",
                outcome.err().unwrap_or(code::OK)
            )?,
        },
        PropertyRequest::Get { ids, len } => {
            for (siid, piid) in ids.into_iter().take(usize::from(len)) {
                write_get(&mut frame, properties, siid, piid)?;
            }
        }
        PropertyRequest::Set { props, len } => {
            // A successful prefix can turn power on while dropping a trailing
            // OFF. Commit only when every status fits, using its actual width.
            let mut staged = properties.clone();
            for item in props.into_iter().take(usize::from(len)) {
                let value = match item.value {
                    WrittenValue::Bool(value) => Value::Bool(value),
                    WrittenValue::Int(value) => Value::Int(value),
                    WrittenValue::Text | WrittenValue::Unsupported => Value::Unsupported,
                };
                let status = staged
                    .write_numeric(item.siid, item.piid, value)
                    .err()
                    .unwrap_or(code::OK);
                if status == code::NO_HANDLER && len == 1 {
                    frame.write_str(" -4006")?;
                    continue;
                }
                write!(frame, " {} {} {status}", item.siid, item.piid)?;
            }
            *properties = staged;
        }
    }
    Ok(frame.finish())
}

fn write_get(frame: &mut Line, properties: &impl Properties, siid: u16, piid: u16) -> fmt::Result {
    write!(frame, " {siid} {piid}")?;
    match properties.read_numeric(siid, piid) {
        Ok(value) => {
            write!(frame, " {} ", code::OK)?;
            frame.value(value)
        }
        Err(status) => write!(frame, " {status}"),
    }
}
