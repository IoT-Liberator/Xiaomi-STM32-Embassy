//! Boot contracts shared by the linker, packer and OLED startup.
//! The transfer describes installed bytes. The entry describes how the
//! loader passes control. The update receiver and the place that survives
//! a warm reset are separate choices.
use crate::{Hardware, Target};

/// Wire envelope and installed payload shape.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Transfer {
    /// Retain the 512-byte header in flash. Length and CRC are the first words.
    Slot,
    /// Strip the 8-byte prefix and the trailing CRC. Install the exact program.
    LengthPrefixed,
    /// Install the padded program, excluding the sum, XOR and CRC trailer.
    Padded,
}

/// Procedure for entering the application from the loader.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Entry {
    /// The caller can resume if early boot returns. Keep its stack until then.
    Call,
    /// Replace the inherited stack and vectors immediately.
    Reset,
}

/// Component responsible for receiving the next application.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Receiver {
    /// Request the slot loader with a sector flag.
    SlotFlag,
    /// Stop the motor and receive and verify the image before resetting.
    Application,
    /// Mark a flash page and reset into the loader.
    PageMark,
}

/// Backend that preserves fault and restart records.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Retention {
    /// A linker reservation the loader leaves intact.
    Sram,
    /// Backup domain retained across warm starts.
    Backup,
}

/// Physical boot protocol of an OLED board.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Boot {
    /// Which bytes are installed and counted in 91:4.
    pub transfer: Transfer,
    /// Who attaches and selects the first vector table.
    pub entry: Entry,
    /// Who receives and verifies an update after the host requests it.
    pub receiver: Receiver,
    /// Storage for motor and restart records.
    pub retention: Retention,
    /// Reset flags that clear retained attempts on this board.
    pub power_mask: u32,
}

/// Independent watchdog reset flag shared by the STM32F1 and F4 families.
pub const WATCHDOG_RESET: u32 = 1 << 29;

impl Boot {
    /// Reason code reported in the MIIO reset diagnostics.
    #[must_use]
    pub const fn reset_cause(self, flags: u32) -> u8 {
        const SOFTWARE: u32 = 1 << 28;
        const WINDOW_WATCHDOG: u32 = 1 << 30;
        if flags & (WATCHDOG_RESET | WINDOW_WATCHDOG) != 0 {
            3
        } else if flags & self.power_mask == 0 && flags & SOFTWARE != 0 {
            1
        } else {
            0
        }
    }
}

impl Transfer {
    /// Program length in the installed transfer, including any padding.
    /// A slot carries its own total length in the OEM header.
    #[must_use]
    pub const fn program_len(self, used: usize, limit: usize) -> usize {
        match self {
            Transfer::Slot | Transfer::LengthPrefixed => used,
            Transfer::Padded => limit,
        }
    }
}

impl Hardware {
    /// Values come from the loader and reset circuits of each design.
    #[must_use]
    pub const fn boot(self) -> Boot {
        const POWER_ON: u32 = 1 << 27;
        const BROWN_OUT: u32 = 1 << 25;
        match self {
            Self::Mb3 => Boot {
                transfer: Transfer::Slot,
                entry: Entry::Call,
                receiver: Receiver::SlotFlag,
                retention: Retention::Sram,
                power_mask: POWER_ON | BROWN_OUT,
            },
            Self::Meb1 => Boot {
                transfer: Transfer::LengthPrefixed,
                entry: Entry::Reset,
                receiver: Receiver::Application,
                retention: Retention::Backup,
                power_mask: POWER_ON,
            },
            Self::Mb5 | Self::Vb4 | Self::Za1 => Boot {
                transfer: Transfer::Padded,
                entry: Entry::Reset,
                receiver: Receiver::PageMark,
                retention: Retention::Backup,
                power_mask: POWER_ON,
            },
        }
    }
}

impl Target {
    /// Container and installed-image contract used to compute 91:4.
    #[must_use]
    pub const fn transfer(self) -> Transfer {
        match self.oled_hardware() {
            Some(hw) => hw.boot().transfer,
            None => Transfer::Padded,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Model;

    #[test]
    fn retention_cannot_change_reset_or_transfer_semantics() {
        for model in Model::ALL {
            let boot = model.hardware().boot();
            let other = Boot {
                retention: match boot.retention {
                    Retention::Sram => Retention::Backup,
                    Retention::Backup => Retention::Sram,
                },
                ..boot
            };
            assert_ne!(boot.retention, other.retention);
            assert_eq!(other.entry, boot.entry);
            assert_eq!(other.receiver, boot.receiver);
            assert_eq!(other.transfer, boot.transfer);
            assert_eq!(
                other.transfer.program_len(1234, model.payload_limit()),
                model.program_len(1234)
            );
            for flags in 0..64 {
                assert_eq!(
                    boot.reset_cause(flags << 25),
                    other.reset_cause(flags << 25)
                );
            }
        }
    }

    #[test]
    fn power_mask_only_qualifies_software_reset() {
        let board = Hardware::Mb3.boot();
        let other = Boot {
            power_mask: 1 << 27,
            ..board
        };
        let brownout_software = (1 << 25) | (1 << 28);
        assert_eq!(board.reset_cause(brownout_software), 0);
        assert_eq!(other.reset_cause(brownout_software), 1);
        for boot in [board, other] {
            assert_eq!(boot.reset_cause(1 << 28), 1);
            assert_eq!(boot.reset_cause((1 << 27) | (1 << 28)), 0);
            assert_eq!(boot.reset_cause(WATCHDOG_RESET | brownout_software), 3);
            assert_eq!(boot.reset_cause(1 << 30), 3);
        }
    }
}
