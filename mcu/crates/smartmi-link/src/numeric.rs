use core::fmt::{self, Write};

use miio_device::{PropertyRequest, Scalar, parse_property_request};

use crate::wire::Line;
use crate::{Frame, Properties, Value, code};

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
                    Scalar::Bool(value) => Value::Bool(value),
                    Scalar::Int(value) => Value::Int(value),
                    Scalar::Text | Scalar::Unsupported => Value::Unsupported,
                };
                let status = staged
                    .write_numeric(item.siid, item.piid, value)
                    .err()
                    .unwrap_or(code::OK);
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
