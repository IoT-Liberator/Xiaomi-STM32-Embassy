use core::fmt::{self, Write};

use miio_device::{PropertyRequest, WrittenValue, parse_property_request};

use crate::wire::Line;
use crate::{Frame, Model, Properties, Revision, Value, code};

pub(crate) fn reply(
    line: &str,
    properties: &mut impl Properties,
    revision: Option<Revision>,
) -> Option<Frame> {
    let request = parse_property_request(line.as_bytes());
    request
        .and_then(|request| result(request, properties, revision).ok())
        .or_else(|| Line::from_line("error \"command error\" -5001"))
}

fn result(
    request: PropertyRequest,
    properties: &mut impl Properties,
    revision: Option<Revision>,
) -> Result<Frame, fmt::Error> {
    let model = revision.map(Revision::model);
    let mut frame = Line::new();
    frame.write_str("result")?;
    let mut accepted = false;
    let mut mask = 0;
    match request {
        // These Smartmi sessions do not expose numeric action handlers.
        PropertyRequest::Action { .. } => return Err(fmt::Error),
        PropertyRequest::Get { ids, len } => {
            for (siid, piid) in ids.into_iter().take(usize::from(len)) {
                write_get(&mut frame, properties, siid, piid, model)?;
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
                if status == code::OK {
                    accepted = true;
                    mask |= staged.numeric_mask(item.siid, item.piid);
                }
                // ZA5 replies without an address when the only SET has no
                // handler. Keep every address in a batch, including failures.
                let status = match (model, status) {
                    (Some(Model::Za5), code::NOT_WRITABLE | code::UNKNOWN) if len == 1 => {
                        frame.write_str(" -4006")?;
                        continue;
                    }
                    (Some(Model::Za5), code::BAD_VALUE) => -4003,
                    (Some(Model::Ca4), code::BAD_VALUE)
                        if matches!((item.siid, item.piid), (2, 1 | 5 | 6) | (5, 2)) =>
                    {
                        -4002
                    }
                    _ => status,
                };
                write!(frame, " {} {} {status}", item.siid, item.piid)?;
            }
            *properties = staged;
        }
    }
    Ok(frame.finish().with_accepted_set(accepted, mask))
}

fn write_get(
    frame: &mut Line,
    properties: &impl Properties,
    siid: u16,
    piid: u16,
    model: Option<Model>,
) -> fmt::Result {
    write!(frame, " {siid} {piid}")?;
    match properties.read_numeric(siid, piid) {
        Ok(value) => {
            write!(frame, " {} ", code::OK)?;
            frame.value(value)
        }
        Err(code::NOT_FOUND) if model == Some(Model::Za5) => frame.write_str(" -4005"),
        Err(status) => write!(frame, " {status}"),
    }
}
