//! Single-property hex transport for particle diagnostics and external air. A GET fills its
//! pending reply. A SET must contain one complete quoted value.
//! In link-service, `host_link/write_service91.rs` forwards decoded SET bytes
//! with the radio origin. The monitor in `particle-diagnostics/src/wire.rs`
//! checks the grant. See `docs/protocols/service-91/particle-diagnostics.md` for the binary fields.

use super::{Device, DueReply};
use crate::{
    EXTENSION_SERVICE, WrittenValue,
    service91_access::{Property, property},
};

/// 120 hex digits and two quotes fit the companion's 127-byte lexical value.
pub(super) const REPLY_MAX: usize = 60;

impl Device {
    /// The reserved air verb never grants rights to any other property.
    #[must_use]
    pub const fn air_request(&self) -> bool {
        self.air_request
    }

    /// The companion can discover the extension with a normal GET.
    /// Source data is returned only to an internal `air_get`.
    #[must_use]
    pub const fn air_get(&self) -> Option<u16> {
        match self.owe {
            DueReply::Get {
                n: 1,
                id: [(EXTENSION_SERVICE, p), ..],
            } if p == 50 || (self.air_request && matches!(property(p), Property::AirGet)) => {
                Some(p)
            }
            _ => None,
        }
    }

    /// Diagnostic property awaiting its value. Batched reads are unavailable.
    #[must_use]
    pub const fn diagnostic_get(&self) -> Option<u16> {
        match self.owe {
            DueReply::Get {
                n: 1,
                id: [(EXTENSION_SERVICE, piid), ..],
            } if matches!(property(piid), Property::DiagnosticGet) => Some(piid),
            _ => None,
        }
    }

    /// Set the pending service 91 binary GET value, up to 60 bytes before hex encoding.
    /// A missing or oversize value leaves the generic unavailable reply in place.
    pub fn set_hex_reply(&mut self, value: &[u8]) -> bool {
        let Some(piid) = self.diagnostic_get().or_else(|| self.air_get()) else {
            return false;
        };
        let mut bytes = [0; REPLY_MAX];
        let Some(dst) = bytes.get_mut(..value.len()) else {
            return false;
        };
        let Ok(len) = u8::try_from(value.len()) else {
            return false;
        };
        if len == 0 {
            return false;
        }
        dst.copy_from_slice(value);
        self.owe = DueReply::Hex { piid, bytes, len };
        true
    }

    /// Decode one complete service 91 hex string. Only use the output on
    /// success. Passing the syntax check never authorizes an active operation.
    #[must_use]
    pub fn service91_hex_write(&self, out: &mut [u8; 48]) -> Option<usize> {
        if self.pending_set_len() != 1
            || self.pending_text_index() != 0
            || !self.pending_text_complete()
        {
            return None;
        }
        let property = self.pending_write(0)?;
        if !matches!(
            (
                property.siid,
                crate::service91_access::property(property.piid),
                property.value
            ),
            (
                EXTENSION_SERVICE,
                Property::DiagnosticSet | Property::AirSet,
                WrittenValue::Text
            )
        ) {
            return None;
        }
        decode_service91_hex(self.pending_text(), out)
    }
}

/// Decode the complete unquoted bytes of a single hex SET. No partial payloads.
#[must_use]
pub fn decode_service91_hex(text: &[u8], out: &mut [u8; 48]) -> Option<usize> {
    let (pairs, rest) = text.as_chunks::<2>();
    if pairs.is_empty() || !rest.is_empty() {
        return None;
    }
    for (byte, &[high, low]) in out.get_mut(..pairs.len())?.iter_mut().zip(pairs) {
        *byte = (nibble(high)? << 4) | nibble(low)?;
    }
    Some(pairs.len())
}

fn nibble(digit: u8) -> Option<u8> {
    u8::try_from(char::from(digit).to_digit(16)?).ok()
}
