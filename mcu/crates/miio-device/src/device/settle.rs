//! The SET or the action the host is waiting for: the caller reads it here, applies it and gives
//! the result codes.

use super::{Device, Owe};
use crate::{Pending, SetProp, code};

impl Device {
    /// `Set` after `down set_properties`, until [`Self::settle_set`].
    /// Statuses must be settled before the next [`Self::poll_tx`], which sends the result.
    #[must_use]
    pub const fn pending(&self) -> Pending {
        match self.owe {
            Owe::Set { settled: false, .. } => Pending::Set,
            Owe::Action { settled: false, .. } => Pending::Action,
            _ => Pending::None,
        }
    }

    /// Number of properties in the pending set. Zero when [`Self::pending`] is `None`.
    #[must_use]
    pub fn set_len(&self) -> usize {
        match self.owe {
            Owe::Set {
                n, settled: false, ..
            } => usize::from(n),
            _ => 0,
        }
    }

    /// Property `index` of the pending set.
    #[must_use]
    pub fn set_prop(&self, index: usize) -> Option<SetProp> {
        match self.owe {
            Owe::Set {
                n,
                prop,
                settled: false,
                ..
            } if index < usize::from(n) => prop.get(index).copied(),
            _ => None,
        }
    }

    /// Index in the pending `set_properties` of the property [`Self::set_text`] belongs to.
    #[must_use]
    pub fn set_text_index(&self) -> usize {
        usize::from(self.text_index)
    }

    /// The first quoted value of the pending `set_properties`, without the quotes, at most
    /// [`crate::TEXT_MAX`] bytes. A longer value is cut: see [`Self::set_text_complete`].
    #[must_use]
    pub fn set_text(&self) -> &[u8] {
        self.text
            .get(..usize::from(self.text_len))
            .unwrap_or_default()
    }

    /// Whether [`Self::set_text`] is the whole quoted value.
    #[must_use]
    pub const fn set_text_complete(&self) -> bool {
        self.text_complete
    }

    /// Statuses for the pending set, in order ([`code`]). Zero is success. Any other value is a
    /// rejection, also for the ESP32 firmware. Missing entries are answered [`code::UNKNOWN`].
    pub fn settle_set(&mut self, codes: &[i32]) {
        if let Owe::Set {
            n, code, settled, ..
        } = &mut self.owe
        {
            let mut index = 0usize;
            let limit = usize::from(*n);
            *settled = true;
            while index < limit {
                if let Some(slot) = code.get_mut(index) {
                    *slot = codes.get(index).copied().unwrap_or(code::UNKNOWN);
                }
                index = index.saturating_add(1);
            }
        }
    }

    /// Service and action ids of the pending action.
    #[must_use]
    pub const fn action(&self) -> Option<(u16, u16)> {
        match self.owe {
            Owe::Action {
                siid,
                aiid,
                settled: false,
                ..
            } => Some((siid, aiid)),
            _ => None,
        }
    }

    /// Result code of the pending action ([`code`]).
    pub fn settle_action(&mut self, result: i32) {
        if let Owe::Action { code, settled, .. } = &mut self.owe {
            *code = result;
            *settled = true;
        }
    }
}
