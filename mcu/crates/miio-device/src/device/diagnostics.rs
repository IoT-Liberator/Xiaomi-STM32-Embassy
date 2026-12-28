//! Single-property hex transport for particle diagnostics. A GET fills its
//! pending reply. A SET must contain one complete quoted value.
//! In link-service, `host_link/write_service91.rs` forwards decoded SET bytes
//! with the radio origin. The monitor in `particle-diagnostics/src/wire.rs`
//! checks the grant. See `docs/PARTICLE_DIAGNOSTICS.md` for the binary fields.

use super::{Device, DueReply};
use crate::{EXTENSION_SERVICE, WrittenValue};

/// 120 hex digits and two quotes fit the companion's 127-byte lexical value.
pub(super) const REPLY_MAX: usize = 60;

impl Device {
    /// Diagnostic property awaiting its value. Batched reads are unavailable.
    #[must_use]
    pub const fn diagnostic_get(&self) -> Option<u16> {
        match self.owe {
            DueReply::Get {
                n: 1,
                id: [(EXTENSION_SERVICE, piid @ (40..=42 | 44 | 46)), ..],
            } => Some(piid),
            _ => None,
        }
    }

    /// Set the pending diagnostic GET value, up to 60 bytes before hex encoding.
    /// A missing or oversize value leaves the generic unavailable reply in place.
    pub fn set_diagnostic_reply(&mut self, value: &[u8]) -> bool {
        let Some(piid) = self.diagnostic_get() else {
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
        self.owe = DueReply::Diagnostic { piid, bytes, len };
        true
    }

    /// Decode one complete 91:43 or 91:45 hex string. Only use the output on
    /// success. Passing the syntax check never authorizes an active operation.
    #[must_use]
    pub fn diagnostic_write(&self, out: &mut [u8; 48]) -> Option<usize> {
        if self.pending_set_len() != 1
            || self.pending_text_index() != 0
            || !self.pending_text_complete()
        {
            return None;
        }
        let property = self.pending_write(0)?;
        if !matches!(
            (property.siid, property.piid, property.value),
            (EXTENSION_SERVICE, 43 | 45, WrittenValue::Text)
        ) {
            return None;
        }
        let (pairs, rest) = self.pending_text().as_chunks::<2>();
        if pairs.is_empty() || !rest.is_empty() {
            return None;
        }
        for (byte, &[high, low]) in out.get_mut(..pairs.len())?.iter_mut().zip(pairs) {
            *byte = (nibble(high)? << 4) | nibble(low)?;
        }
        Some(pairs.len())
    }
}

fn nibble(digit: u8) -> Option<u8> {
    u8::try_from(char::from(digit).to_digit(16)?).ok()
}
