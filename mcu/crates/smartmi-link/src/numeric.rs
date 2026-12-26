use core::fmt::{self, Write};

use miio_device::{LINE_MAX, PropertyRequest, Scalar, parse_property_request};

use crate::{Frame, Properties, Value, code};

pub(crate) fn reply(line: &str, properties: &mut impl Properties) -> Option<Frame> {
    let Some(request) = parse_property_request(line.as_bytes()) else {
        return Frame::from_line("error \"command error\" -5001");
    };
    let mut frame = Frame::new();
    frame.write_str("result").ok()?;
    match request {
        PropertyRequest::Get { ids, len } => {
            for (siid, piid) in ids.into_iter().take(usize::from(len)) {
                let mark = frame.len();
                if write_get(&mut frame, properties, siid, piid).is_err() {
                    frame.rewind(mark);
                    break;
                }
            }
        }
        PropertyRequest::Set { props, len } => {
            for item in props.into_iter().take(usize::from(len)) {
                let mark = frame.len();
                if write!(frame, " {} {}", item.siid, item.piid).is_err()
                    || frame.len() + 12 > LINE_MAX
                {
                    // Reserve space for a space and any i32 status before applying the SET.
                    frame.rewind(mark);
                    break;
                }
                let value = match item.value {
                    Scalar::Bool(value) => Value::Bool(value),
                    Scalar::Int(value) => Value::Int(value),
                    Scalar::Text | Scalar::Unsupported => Value::Unsupported,
                };
                let status = properties
                    .write_numeric(item.siid, item.piid, value)
                    .err()
                    .unwrap_or(code::OK);
                write!(frame, " {status}").ok()?;
            }
        }
    }
    Some(frame.finish())
}

fn write_get(frame: &mut Frame, properties: &impl Properties, siid: u16, piid: u16) -> fmt::Result {
    write!(frame, " {siid} {piid}")?;
    match properties.read_numeric(siid, piid) {
        Ok(value) => {
            write!(frame, " {} ", code::OK)?;
            frame.value(value)
        }
        Err(status) => write!(frame, " {status}"),
    }
}
