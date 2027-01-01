//! One press clock per independent key or chord group. A cancelled press
//! consumes its release. Only the configured pair can supersede a held key.
/// Timing state of an independent key or a group of keys.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Press {
    /// All inputs have been released.
    Released,
    /// Waiting for an all-released sample after cancellation or reset.
    Cancelled,
    /// Current key or chord and acquisition time since boot.
    Held {
        /// Logical keys currently down.
        mask: u8,
        /// Press time in milliseconds.
        at: u64,
    },
}

/// A change of state or an elapsed-time observation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Event {
    /// A fresh key or the start of its configured chord.
    Start,
    /// Milliseconds since the key or chord started.
    Held(u64),
    /// The first key of a chord was released, or a single press ended.
    Released {
        /// Mask before release.
        mask: u8,
        /// Duration in milliseconds.
        elapsed: u64,
    },
}

impl Press {
    /// Advance using the sample time. Pass None for an independent key,
    /// or the single permitted chord mask for a group of keys.
    #[inline]
    pub fn sample(&mut self, pair: Option<u8>, mask: u8, now: u64) -> Option<Event> {
        if mask == 0 {
            let Self::Held { mask, at } = core::mem::replace(self, Self::Released) else {
                return None;
            };
            return Some(Event::Released {
                mask,
                elapsed: now.saturating_sub(at),
            });
        }
        match *self {
            Self::Cancelled => return None,
            Self::Released if mask.is_power_of_two() || pair == Some(mask) => {}
            Self::Held { mask: key, at } if mask == key => {
                return Some(Event::Held(now.saturating_sub(at)));
            }
            Self::Held { mask: key, .. } if pair == Some(mask) && key & mask == key => {}
            Self::Held { mask: key, at } if pair == Some(key) && mask & key == mask => {
                *self = Self::Cancelled;
                return Some(Event::Released {
                    mask: key,
                    elapsed: now.saturating_sub(at),
                });
            }
            _ => {
                *self = Self::Cancelled;
                return None;
            }
        }
        *self = Self::Held { mask, at: now };
        Some(Event::Start)
    }
}
