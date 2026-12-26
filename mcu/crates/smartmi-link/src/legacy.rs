use core::fmt::Write;

use crate::wire::Line;
use crate::{Frame, Properties, Value, code};

const METHOD_NOT_FOUND: &str = "error \"method not found\" -5000";
const INVALID_ARGUMENT: &str = "error \"invalid arg\" -5001";

pub(crate) fn reply(command: &str, properties: &mut impl Properties) -> Option<Frame> {
    let (method, args) = command.split_once(' ').unwrap_or((command, ""));
    let args = args.trim_start_matches(' ');
    if method == "get_prop" && !args.is_empty() {
        return read(args, properties);
    }
    let Some(name) = method.strip_prefix("set_") else {
        return Line::from_line(METHOD_NOT_FOUND);
    };
    let outcome = properties.write_legacy(name, parse_value(args));
    let result = match outcome {
        Ok(()) => "result \"ok\"",
        Err(code::POWER_OFF) => "error \"device_poweroff\" -6011",
        Err(code::UNKNOWN | code::NOT_WRITABLE) => METHOD_NOT_FOUND,
        Err(_) => INVALID_ARGUMENT,
    };
    let mask = if outcome.is_ok() {
        properties.legacy_mask(name)
    } else {
        0
    };
    Some(Line::from_line(result)?.with_accepted_set(outcome.is_ok(), mask))
}

fn read(args: &str, properties: &impl Properties) -> Option<Frame> {
    let mut frame = Line::new();
    frame.write_str("result ").ok()?;
    // The name list is one token. A space separates arguments, whereas a comma
    // within the token separates property names.
    let list = args.split(' ').next()?;
    for (index, token) in list.split(',').enumerate() {
        let value = token
            .strip_prefix('"')
            .and_then(|token| token.strip_suffix('"'))
            .and_then(|name| properties.read_legacy(name).ok())
            .unwrap_or(Value::Text("null"));
        if (index != 0 && frame.write_char(',').is_err()) || frame.value(value).is_err() {
            return Line::from_line(INVALID_ARGUMENT);
        }
    }
    Some(frame.finish())
}

fn parse_value(arg: &str) -> Value {
    match arg {
        "\"on\"" => Value::Text("on"),
        "\"off\"" => Value::Text("off"),
        "\"normal\"" => Value::Text("normal"),
        "\"natural\"" => Value::Text("natural"),
        _ => arg.parse::<i32>().map_or(Value::Unsupported, Value::Int),
    }
}
