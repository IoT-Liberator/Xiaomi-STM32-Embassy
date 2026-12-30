//! The single-property, read-only range query on service 91. The device
//! resolves the domain using its current property view after negotiation.

use core::fmt;

use crate::{Number, code, line, text::Writer};

pub use crate::capabilities::PROPERTY_RANGES as CAPABILITY;

/// A Xiaomi property and which of its domains the radio requests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Query {
    /// Service ID.
    pub siid: u16,
    /// Property ID.
    pub piid: u16,
    /// 0 for GET, 1 for SET. Neither changes the property.
    pub op: u8,
}

/// A uniform inclusive domain, in units scaled by `10^decimals`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Domain {
    /// Lower bound.
    pub min: i32,
    /// Upper bound.
    pub max: i32,
    /// Positive increment in the same scaled units as the bounds.
    pub step: i32,
    /// Number of decimal places, from zero to six.
    pub decimals: u8,
}

/// Parse `range_get 91 62 <siid> <piid> <op>` without the `down` prefix.
/// Returns `None` for unrelated commands, or `BAD_VALUE` for malformed arguments.
#[must_use]
pub fn parse(command: &str) -> Option<Result<Query, i32>> {
    let mut tokens = command
        .as_bytes()
        .split(|&b| b == b' ')
        .filter(|token| !token.is_empty());
    if tokens.next()? != b"range_get" {
        return None;
    }
    let query = (|| {
        if tokens.next()? != b"91" || tokens.next()? != b"62" {
            return None;
        }
        let id = |token| u16::try_from(line::decimal(token)?).ok();
        let siid = id(tokens.next()?)?;
        let piid = id(tokens.next()?)?;
        let op = match tokens.next()? {
            b"0" => 0,
            b"1" => 1,
            _ => return None,
        };
        (siid != 0 && piid != 0 && tokens.next().is_none()).then_some(Query { siid, piid, op })
    })();
    Some(query.ok_or(code::BAD_VALUE))
}

/// Write one complete `result 91 62 ...` line without the terminating CR.
/// The resolver is called only for a valid parsed query.
///
/// # Errors
/// Returns [`fmt::Error`] if the output cannot hold the full line.
pub fn write(
    out: &mut impl fmt::Write,
    query: Result<Query, i32>,
    resolve: impl FnOnce(Query) -> Result<Domain, i32>,
) -> fmt::Result {
    out.write_str("result 91 62 ")?;
    let (query, domain) = match query.and_then(|query| resolve(query).map(|domain| (query, domain)))
    {
        Ok((query, domain))
            if domain.min <= domain.max && domain.step > 0 && domain.decimals <= 6 =>
        {
            (query, domain)
        }
        Ok(_) => return write_integer(out, code::UNKNOWN),
        Err(status) => return write_integer(out, status),
    };
    out.write_str("0 \"1")?;
    for field in [
        i32::from(query.siid),
        i32::from(query.piid),
        i32::from(query.op),
        domain.min,
        domain.max,
        domain.step,
        i32::from(domain.decimals),
    ] {
        out.write_str(",")?;
        write_integer(out, field)?;
    }
    out.write_str("\"")
}

fn write_integer(out: &mut impl fmt::Write, value: i32) -> fmt::Result {
    let mut bytes = [0; 11]; // Enough for "-2147483648".
    let n = Number::Integer(value)
        .encode(&mut bytes)
        .ok_or(fmt::Error)?;
    let text = core::str::from_utf8(bytes.get(..n).ok_or(fmt::Error)?).map_err(|_| fmt::Error)?;
    out.write_str(text)
}

impl fmt::Write for Writer<'_> {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        self.str(text).map_err(|()| fmt::Error)
    }
}
