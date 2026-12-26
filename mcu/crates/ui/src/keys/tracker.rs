//! One press clock for edge-driven and polled panels. Only a configured pair
//! may replace a key already down. Its time starts at the second press.
use super::layout::KeyMap;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Press {
    WaitForRelease,
    Idle,
    Down { mask: u8, at: u64 },
}

pub(crate) enum Event {
    Start,
    Held(u64),
    Released { mask: u8, elapsed: u64 },
}

impl Press {
    pub fn sample(&mut self, map: &KeyMap, mask: u8, now: u64) -> Option<Event> {
        if mask == 0 {
            let Self::Down { mask, at } = core::mem::replace(self, Self::Idle) else {
                return None;
            };
            return Some(Event::Released {
                mask,
                elapsed: now.saturating_sub(at),
            });
        }
        match *self {
            Self::WaitForRelease => return None,
            Self::Idle if mask.is_power_of_two() || mask == map.pair => {}
            Self::Down { mask: key, at } if mask == key => {
                return Some(Event::Held(now.saturating_sub(at)));
            }
            Self::Down { mask: key, .. } if mask == map.pair && key & map.pair == key => {}
            Self::Down { mask: key, at } if key == map.pair && mask & map.pair == mask => {
                *self = Self::WaitForRelease;
                return Some(Event::Released {
                    mask: key,
                    elapsed: now.saturating_sub(at),
                });
            }
            _ => {
                *self = Self::WaitForRelease;
                return None;
            }
        }
        *self = Self::Down { mask, at: now };
        Some(Event::Start)
    }
}
