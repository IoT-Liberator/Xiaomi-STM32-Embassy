//! How the motor supervisor tells the link about the door and the motor: one atomic word with the
//! levels and what became asserted. The supervisor task of the 3H publishes it, its link task takes
//! it.

/// One flag per supervisor condition that is reported to the host: either the current levels,
/// or the conditions that became asserted since the link task last looked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SupervisorLevels {
    /// The door is open.
    pub door_open: bool,
    /// A stall retry backoff is active.
    pub stall_backoff: bool,
    /// The motor fault is latched.
    pub latched: bool,
}

/// The word through which the supervisor hands its levels to the link task.
///
/// It holds the current level of each condition and, for each, a sticky flag that is set
/// when the level *becomes* asserted and cleared when the link task takes it. A level that
/// merely stays asserted does not set the flag again: otherwise a door that was reported
/// open and then closed would look like a second opening.
pub mod status_word {
    use super::SupervisorLevels;

    const DOOR_OPEN: u32 = 1 << 0;
    const STALL_BACKOFF: u32 = 1 << 1;
    const LATCHED: u32 = 1 << 2;
    const LEVELS: u32 = DOOR_OPEN | STALL_BACKOFF | LATCHED;
    /// The sticky flag of each level sits this many bits higher.
    const SEEN_SHIFT: u32 = 8;

    const fn bits(levels: SupervisorLevels) -> u32 {
        (if levels.door_open { DOOR_OPEN } else { 0 })
            | (if levels.stall_backoff {
                STALL_BACKOFF
            } else {
                0
            })
            | (if levels.latched { LATCHED } else { 0 })
    }

    const fn from_bits(bits: u32) -> SupervisorLevels {
        SupervisorLevels {
            door_open: bits & DOOR_OPEN != 0,
            stall_backoff: bits & STALL_BACKOFF != 0,
            latched: bits & LATCHED != 0,
        }
    }

    /// The word after the supervisor published `levels` on top of `previous`.
    #[must_use]
    pub const fn published(previous: u32, levels: SupervisorLevels) -> u32 {
        let now = bits(levels);
        let rising = now & !(previous & LEVELS);
        (previous & !LEVELS) | now | (rising << SEEN_SHIFT)
    }

    /// Whether publishing `levels` on top of `previous` changes a level.
    #[must_use]
    pub const fn level_changes(previous: u32, levels: SupervisorLevels) -> bool {
        previous & LEVELS != bits(levels)
    }

    /// The word after the link task took the flags.
    #[must_use]
    pub const fn taken(word: u32) -> u32 {
        word & LEVELS
    }

    /// The current levels in `word`.
    #[must_use]
    pub const fn now(word: u32) -> SupervisorLevels {
        from_bits(word & LEVELS)
    }

    /// The conditions that became asserted since the flags were last taken.
    #[must_use]
    pub const fn seen(word: u32) -> SupervisorLevels {
        from_bits((word >> SEEN_SHIFT) & LEVELS)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        const CLOSED: SupervisorLevels = SupervisorLevels {
            door_open: false,
            stall_backoff: false,
            latched: false,
        };
        const OPEN: SupervisorLevels = SupervisorLevels {
            door_open: true,
            ..CLOSED
        };

        #[test]
        fn a_sustained_level_is_flagged_once() {
            let mut word = published(0, OPEN);
            assert!(seen(word).door_open && now(word).door_open);
            word = taken(word);
            // Several supervisor steps with the door still open, then it closes.
            for _ in 0..3 {
                assert!(!level_changes(word, OPEN));
                word = published(word, OPEN);
            }
            assert!(level_changes(word, CLOSED));
            word = published(word, CLOSED);
            assert_eq!(
                seen(word),
                CLOSED,
                "the reported opening must not be flagged again"
            );
            assert_eq!(now(word), CLOSED);
        }

        #[test]
        fn an_opening_that_ended_before_the_take_is_still_flagged() {
            let mut word = published(0, OPEN);
            word = published(word, CLOSED);
            word = published(word, CLOSED);
            assert!(seen(word).door_open && !now(word).door_open);
            word = taken(word);
            assert_eq!((seen(word), now(word)), (CLOSED, CLOSED));
        }

        #[test]
        fn each_level_has_its_own_flag_and_taking_keeps_the_levels() {
            let all = SupervisorLevels {
                door_open: true,
                stall_backoff: true,
                latched: true,
            };
            let stall = SupervisorLevels {
                stall_backoff: true,
                ..CLOSED
            };
            let mut word = published(0, stall);
            assert_eq!(seen(word), stall);
            word = taken(word);
            word = published(word, all);
            assert_eq!(
                seen(word),
                SupervisorLevels {
                    stall_backoff: false,
                    ..all
                }
            );
            assert_eq!(now(taken(word)), all);
        }
    }
}
