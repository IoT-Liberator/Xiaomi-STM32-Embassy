//! The pairing code, MIIO 91:20 (docs/protocols/service-91/README.md §4). It is never logged. The link checks a
//! request, keeps a copy for the display and tells the application to hide it again on an empty
//! value and when the host stops answering polls. A value with the timeout alone is a window opened
//! without a code (by a controller): the display keeps its normal screen with a Matter mark and
//! the time left.

use miio_device::code;

/// Longest `MT:` payload, bytes.
pub const PAYLOAD_MAX: usize = 64;
/// Longest manual code, digits.
pub const MANUAL_MAX: usize = 21;

/// Longest window the MCU shows a code for, in seconds.
pub const TIMEOUT_MAX_S: u16 = 900;

/// A pairing code to show. Held in RAM only and wiped when dropped from the link.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct QrShow {
    payload: [u8; PAYLOAD_MAX],
    payload_len: u8,
    manual: [u8; MANUAL_MAX],
    manual_len: u8,
    /// Seconds to show it for, 1–900.
    pub timeout_s: u16,
}

impl core::fmt::Debug for QrShow {
    // The payload and the code must never reach a log: they let anybody pair.
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("QrShow")
            .field("timeout_s", &self.timeout_s)
            .finish_non_exhaustive()
    }
}

impl QrShow {
    /// The `MT:` payload.
    #[must_use]
    pub fn payload(&self) -> &str {
        str_of(&self.payload, self.payload_len)
    }

    /// The manual pairing code.
    #[must_use]
    pub fn manual(&self) -> &str {
        str_of(&self.manual, self.manual_len)
    }
}

fn str_of(bytes: &[u8], len: u8) -> &str {
    core::str::from_utf8(bytes.get(..usize::from(len)).unwrap_or(&[])).unwrap_or("")
}

/// What the display should do with the pairing code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QrRequest {
    /// Show this code.
    Show(QrShow),
    /// A window without a code: mark the normal screen for this many seconds, 1–900.
    Window(u16),
    /// Hide and wipe any code or mark shown.
    Hide,
}

/// A timeout field: decimal digits, 1–900.
fn timeout(field: &[u8]) -> Result<u16, i32> {
    core::str::from_utf8(field)
        .ok()
        .filter(|t| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|t| t.parse::<u16>().ok())
        .filter(|t| (1..=TIMEOUT_MAX_S).contains(t))
        .ok_or(code::BAD_VALUE)
}

/// Check a 91:20 value (without its quotes) and copy it. An empty value hides the code; the
/// timeout alone marks a window without a code.
///
/// # Errors
/// [`code::BAD_VALUE`]: a timeout of 0 or above 900, a manual code that is not 11 or 21 digits,
/// a payload the screen cannot draw, or two fields.
pub fn parse(value: &[u8]) -> Result<QrRequest, i32> {
    if value.is_empty() {
        return Ok(QrRequest::Hide);
    }
    if !value.contains(&b',') {
        return timeout(value).map(QrRequest::Window);
    }
    let mut parts = value.splitn(3, |&b| b == b',');
    let (Some(timeout_field), Some(manual), Some(payload)) =
        (parts.next(), parts.next(), parts.next())
    else {
        return Err(code::BAD_VALUE);
    };
    let timeout_s = timeout(timeout_field)?;
    if !matches!(manual.len(), 11 | 21) || !manual.iter().all(u8::is_ascii_digit) {
        return Err(code::BAD_VALUE);
    }
    let text = core::str::from_utf8(payload).map_err(|_| code::BAD_VALUE)?;
    if payload.len() > PAYLOAD_MAX || pairing_qr::Qr::encode(text).is_err() {
        return Err(code::BAD_VALUE);
    }
    let mut show = QrShow {
        payload: [0; PAYLOAD_MAX],
        payload_len: 0,
        manual: [0; MANUAL_MAX],
        manual_len: 0,
        timeout_s,
    };
    if let (Some(dst), Ok(len)) = (
        show.payload.get_mut(..payload.len()),
        u8::try_from(payload.len()),
    ) {
        dst.copy_from_slice(payload);
        show.payload_len = len;
    }
    if let (Some(dst), Ok(len)) = (
        show.manual.get_mut(..manual.len()),
        u8::try_from(manual.len()),
    ) {
        dst.copy_from_slice(manual);
        show.manual_len = len;
    }
    Ok(QrRequest::Show(show))
}
