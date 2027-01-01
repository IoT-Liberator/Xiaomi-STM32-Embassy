//! One MIIO line, already stripped of its CR. Total over any byte string.

use crate::{NetState, PropertyWrite, WrittenValue};

/// Two leading tokens plus 32 set triples.
const TOKENS: usize = 2 + 3 * BATCH_MAX;
const BATCH_MAX: usize = crate::BATCH_MAX;

#[derive(Clone, Copy)]
struct Span {
    start: u16,
    end: u16,
}

// No heap here: the batch arrays stay inline.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Parsed {
    /// Bare `ok`. Acknowledges model, version, a report, or a result. Not an upgrade.
    Ok,
    Error,
    DownNone,
    DownNet(NetState),
    /// `MIIO_net_change updating <percent>`, 0–100 (an extension; see `progress`).
    DownUpdating(u8),
    /// Reserved for the companion's local queue, never a generic property RPC.
    AirGet(u16),
    AirSet(PropertyWrite, (u16, u16, u8)),
    RangeGet(Result<crate::range::Query, i32>),
    DownGet {
        n: u8,
        id: [(u16, u16); BATCH_MAX],
    },
    DownSet {
        n: u8,
        prop: [PropertyWrite; BATCH_MAX],
        /// Bytes of the first quoted value, without the quotes, and the index of its property
        /// (`u8::MAX` when there is none).
        text: (u16, u16, u8),
    },
    DownAction {
        siid: u16,
        aiid: u16,
    },
    /// `down update_fw`: the stock request to enter the bootloader's update window. True: with
    /// one of the words `auto` and `force`, which some products take.
    DownUpdateFw(bool),
    /// `down MIIO_model_req`: the ESP32 asks for the model line again.
    DownModelReq,
    /// `down MIIO_mcu_version_req`: the ESP32 asks for the version line again.
    DownVersionReq,
    /// `down <kind>` with a kind the stock MCU does not list. It answers
    /// `error "command error" -5001`.
    DownUnknown,
    Other,
}

pub(crate) fn parse(line: &[u8]) -> Parsed {
    parse_line::<true>(line)
}

// Numeric sessions have no private companion queue. Compile its verbs out
// so the 8 KiB controllers never reserve a second batch on the stack.
#[inline(never)]
fn parse_line<const COMPANION: bool>(line: &[u8]) -> Parsed {
    if COMPANION
        && let Some(command) = line.trim_ascii_start().strip_prefix(b"down ")
        && command.trim_ascii_start().starts_with(b"range_get")
        && let Ok(command) = core::str::from_utf8(command)
        && let Some(query) = crate::range::parse(command)
    {
        // The reserved envelope has its own argument status, even for an
        // incomplete command that the quoted property scanner would drop.
        return Parsed::RangeGet(query);
    }
    let mut spans = [Span { start: 0, end: 0 }; TOKENS];
    let Ok(count) = tokens(line, &mut spans) else {
        return Parsed::Other;
    };
    let Some(verb) = piece(line, &spans, count, 0) else {
        return Parsed::Other;
    };
    // Extra arguments make a known command malformed. Only an unknown kind
    // should trigger the stock "command error" reply.
    let exact = |n, parsed| if count == n { parsed } else { Parsed::Other };
    match verb {
        b"ok" => exact(1, Parsed::Ok),
        b"error" => exact(1, Parsed::Error),
        b"down" => match piece(line, &spans, count, 1) {
            None => Parsed::Other,
            Some(b"get_properties") => get(line, &spans, count),
            Some(b"set_properties") => set(line, &spans, count),
            Some(b"air_get") if COMPANION => match get(line, &spans, count) {
                Parsed::DownGet {
                    n: 1,
                    id: [(91, piid @ 50..=59), ..],
                } => Parsed::AirGet(piid),
                _ => Parsed::DownUnknown,
            },
            Some(b"air_set") if COMPANION => match set(line, &spans, count) {
                Parsed::DownSet {
                    n: 1,
                    prop:
                        [
                            item @ PropertyWrite {
                                siid: 91,
                                piid: 50..=59,
                                ..
                            },
                            ..,
                        ],
                    text,
                } => Parsed::AirSet(item, text),
                _ => Parsed::DownUnknown,
            },
            Some(b"action") => action(line, &spans, count),
            Some(b"none") => exact(2, Parsed::DownNone),
            Some(b"MIIO_net_change") => net(line, &spans, count),
            Some(b"MIIO_model_req") => exact(2, Parsed::DownModelReq),
            Some(b"MIIO_mcu_version_req") => exact(2, Parsed::DownVersionReq),
            Some(b"update_fw") => match (count, piece(line, &spans, count, 2)) {
                (2, _) => Parsed::DownUpdateFw(false),
                (3, Some(b"auto" | b"force")) => Parsed::DownUpdateFw(true),
                _ => Parsed::Other,
            },
            Some(_) => Parsed::DownUnknown,
        },
        _ => Parsed::Other,
    }
}

fn get(line: &[u8], spans: &[Span], count: usize) -> Parsed {
    let Some(pairs) = batch_len(count, 2) else {
        return Parsed::Other;
    };
    let mut id = [(0u16, 0u16); BATCH_MAX];
    let mut index = 0usize;
    while index < pairs {
        let base = index.saturating_mul(2).saturating_add(2);
        let Some(siid) = ident(piece(line, spans, count, base)) else {
            return Parsed::Other;
        };
        let Some(piid) = ident(piece(line, spans, count, base.saturating_add(1))) else {
            return Parsed::Other;
        };
        if let Some(slot) = id.get_mut(index) {
            *slot = (siid, piid);
        }
        index = index.saturating_add(1);
    }
    let Ok(n) = u8::try_from(pairs) else {
        return Parsed::Other;
    };
    Parsed::DownGet { n, id }
}

fn net(line: &[u8], spans: &[Span], count: usize) -> Parsed {
    if count == 4 {
        // `updating <percent>`: only that token takes a value, only 0–100 in plain digits.
        return match (piece(line, spans, count, 2), piece(line, spans, count, 3)) {
            (Some(b"updating"), Some(value)) => unsigned(value)
                .and_then(|v| u8::try_from(v).ok())
                .filter(|&v| v <= crate::progress::DONE)
                .map_or(Parsed::Other, Parsed::DownUpdating),
            _ => Parsed::Other,
        };
    }
    if count != 3 {
        return Parsed::Other;
    }
    piece(line, spans, count, 2).map_or(Parsed::Other, net_token)
}

/// One network token, as `MIIO_net_change` and the answer to `net` carry it.
pub(crate) fn net_token(token: &[u8]) -> Parsed {
    match token {
        b"unprov" => Parsed::DownNet(NetState::Unprov),
        b"uap" => Parsed::DownNet(NetState::Uap),
        b"offline" => Parsed::DownNet(NetState::Offline),
        b"local" => Parsed::DownNet(NetState::Local),
        b"cloud" => Parsed::DownNet(NetState::Cloud),
        b"updating" => Parsed::DownNet(NetState::Updating),
        b"stop" => Parsed::DownNet(NetState::Stop),
        _ => Parsed::Other,
    }
}

/// A whole line that is one decimal `u32` (the answer to `time posix`).
pub(crate) fn decimal(line: &[u8]) -> Option<u32> {
    unsigned(line)
}

fn set(line: &[u8], spans: &[Span], count: usize) -> Parsed {
    let Some(triples) = batch_len(count, 3) else {
        return Parsed::Other;
    };
    let mut prop = [PropertyWrite::EMPTY; BATCH_MAX];
    let mut text = (0u16, 0u16, u8::MAX);
    let mut index = 0usize;
    while index < triples {
        let base = index.saturating_mul(3).saturating_add(2);
        let Some(siid) = ident(piece(line, spans, count, base)) else {
            return Parsed::Other;
        };
        let Some(piid) = ident(piece(line, spans, count, base.saturating_add(1))) else {
            return Parsed::Other;
        };
        let Some(raw) = piece(line, spans, count, base.saturating_add(2)) else {
            return Parsed::Other;
        };
        let value = scalar(raw);
        if value == WrittenValue::Text
            && text.2 == u8::MAX
            && let Some(span) = spans.get(base.saturating_add(2))
            && let Ok(at) = u8::try_from(index)
        {
            text = (span.start.saturating_add(1), span.end.saturating_sub(1), at);
        }
        if let Some(slot) = prop.get_mut(index) {
            *slot = PropertyWrite { siid, piid, value };
        }
        index = index.saturating_add(1);
    }
    let Ok(n) = u8::try_from(triples) else {
        return Parsed::Other;
    };
    Parsed::DownSet { n, prop, text }
}

fn action(line: &[u8], spans: &[Span], count: usize) -> Parsed {
    if count != 4 {
        return Parsed::Other;
    }
    let Some(siid) = ident(piece(line, spans, count, 2)) else {
        return Parsed::Other;
    };
    let Some(aiid) = ident(piece(line, spans, count, 3)) else {
        return Parsed::Other;
    };
    Parsed::DownAction { siid, aiid }
}

/// `count` includes the two leading tokens. `width` is 2 (get) or 3 (set).
fn batch_len(count: usize, width: usize) -> Option<usize> {
    let body = count.checked_sub(2)?;
    if width == 0 || !body.is_multiple_of(width) {
        return None;
    }
    let n = body.checked_div(width)?;
    (1..=BATCH_MAX).contains(&n).then_some(n)
}

fn ident(token: Option<&[u8]>) -> Option<u16> {
    let value = integer(token?)?;
    u16::try_from(value).ok().filter(|id| *id >= 1)
}

fn scalar(token: &[u8]) -> WrittenValue {
    if token == b"true" {
        WrittenValue::Bool(true)
    } else if token == b"false" {
        WrittenValue::Bool(false)
    } else if let Some(value) = integer(token) {
        WrittenValue::Int(value)
    } else if token.len() >= 2 && token.starts_with(b"\"") && token.ends_with(b"\"") {
        WrittenValue::Text
    } else {
        WrittenValue::Unsupported
    }
}

/// Decimal `u32`. No sign. Leading zeros are the same value. Overflow is `None`.
fn unsigned(token: &[u8]) -> Option<u32> {
    if token.is_empty() {
        return None;
    }
    let mut value: u32 = 0;
    for &byte in token {
        if !byte.is_ascii_digit() {
            return None;
        }
        let digit = u32::from(byte.saturating_sub(b'0'));
        value = value.checked_mul(10)?.checked_add(digit)?;
    }
    Some(value)
}

fn integer(token: &[u8]) -> Option<i32> {
    let (negative, digits) = if let Some(rest) = token.strip_prefix(b"-") {
        (true, rest)
    } else {
        (false, token)
    };
    if digits.is_empty() {
        return None;
    }
    let mut value: i32 = 0;
    for &byte in digits {
        if !byte.is_ascii_digit() {
            return None;
        }
        let digit = i32::from(byte.saturating_sub(b'0'));
        value = value.checked_mul(10)?.checked_add(digit)?;
    }
    if negative {
        value.checked_neg()
    } else {
        Some(value)
    }
}

fn piece<'a>(line: &'a [u8], spans: &[Span], count: usize, index: usize) -> Option<&'a [u8]> {
    if index >= count {
        return None;
    }
    let span = spans.get(index)?;
    line.get(usize::from(span.start)..usize::from(span.end))
}

fn tokens(line: &[u8], spans: &mut [Span]) -> Result<usize, ()> {
    let mut count = 0usize;
    let mut index = 0usize;
    while index < line.len() {
        while line.get(index) == Some(&b' ') {
            index = index.saturating_add(1);
        }
        if index >= line.len() {
            break;
        }
        let start = index;
        let mut quoted = false;
        let mut escaped = false;
        while index < line.len() {
            let byte = *line.get(index).ok_or(())?;
            if !quoted && byte == b' ' {
                break;
            }
            if escaped {
                escaped = false;
            } else if byte == b'\\' && quoted {
                escaped = true;
            } else if byte == b'"' {
                quoted = !quoted;
            }
            index = index.saturating_add(1);
        }
        if quoted || escaped || count >= TOKENS {
            return Err(());
        }
        let start = u16::try_from(start).map_err(|_| ())?;
        let end = u16::try_from(index).map_err(|_| ())?;
        *spans.get_mut(count).ok_or(())? = Span { start, end };
        count = count.saturating_add(1);
    }
    Ok(count)
}

/// The numeric property subset shared by appliances on the same UART transport.
pub enum PropertyRequest<'a> {
    /// An action without arguments.
    Action {
        /// Service ID.
        siid: u16,
        /// Action ID.
        aiid: u16,
    },
    /// A complete batch of addresses in request order.
    Get(&'a [(u16, u16)]),
    /// A complete batch of properties in request order.
    Set {
        /// Properties and scalars borrowed directly from the parser.
        props: &'a [PropertyWrite],
        /// Complete first text token and its index. Overlong tokens are unusable.
        text: Option<(u8, &'a [u8])>,
    },
}

/// Dispatch the numeric subset without copying a second 32-item batch onto
/// the stack. The handler borrows both the decoded scalars and the input line.
/// Other commands, including update requests, stay outside this interface.
pub fn with_property_request<T>(
    line: &[u8],
    handler: impl FnOnce(PropertyRequest<'_>) -> T,
) -> Option<T> {
    if line.len() > crate::LINE_MAX {
        return None;
    }
    match &parse_line::<false>(line) {
        Parsed::DownAction { siid, aiid } => Some(handler(PropertyRequest::Action {
            siid: *siid,
            aiid: *aiid,
        })),
        Parsed::DownGet { n, id } => {
            Some(handler(PropertyRequest::Get(id.get(..usize::from(*n))?)))
        }
        Parsed::DownSet {
            n,
            prop,
            text: (start, end, at),
        } => Some(handler(PropertyRequest::Set {
            text: line
                .get(usize::from(*start)..usize::from(*end))
                .filter(|s| at < n && s.len() <= crate::TEXT_MAX)
                .map(|s| (*at, s)),
            props: prop.get(..usize::from(*n))?,
        })),
        _ => None,
    }
}

/// Decode the radio's answer to an MCU network query.
#[must_use]
pub fn parse_network_reply(line: &[u8]) -> Option<NetState> {
    match net_token(line) {
        Parsed::DownNet(state) => Some(state),
        _ => None,
    }
}
