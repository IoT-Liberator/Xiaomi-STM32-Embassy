//! Boot contracts shared by the linker, packer and OLED startup.
//! The transfer describes installed bytes. The entry describes how the
//! loader passes control and where the first attempt can be counted safely.
//! A cold reset can leave motor history intact in a separately powered domain.
#[path = "../../loaders/purifier.rs"]
mod loaders;
use crate::{Product, Target, memory::Retention};
pub use loaders::*;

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
    /// Count in reserved SRAM without touching the caller's stack. The
    /// loader resumes if the entry returns.
    Call,
    /// Replace the inherited stack and vectors immediately, then count
    /// the attempt in the selected backend before initializing RAM.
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

/// Trust boundary of the saved contact stop and diagnostic note.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ColdHistory {
    /// Main power was lost. Even a plausible SRAM word is untrusted.
    Lost,
    /// The backup domain can survive loss of main power.
    Retained,
}

/// Electrical reset behaviour, independent of the installed image and
/// of which code receives the next transfer.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ResetCircuit {
    /// Can the backup register domain survive loss of main power?
    pub history: ColdHistory,
    /// RCC reset flags that invalidate the motor latch.
    pub power_mask: u32,
}

impl ResetCircuit {
    /// Power-on reset invalidates retained history even in backup registers.
    pub const POWER_ON: Self = Self {
        history: ColdHistory::Lost,
        power_mask: 1 << 27,
    };
    /// Both power-on and brown-out reset invalidate retained history.
    pub const POWER_AND_BROWNOUT: Self = Self {
        power_mask: Self::POWER_ON.power_mask | (1 << 25),
        ..Self::POWER_ON
    };
    /// A separately supplied backup domain can preserve the last note.
    pub const POWER_ON_BACKED: Self = Self {
        history: ColdHistory::Retained,
        ..Self::POWER_ON
    };
}

/// What the motor and diagnostics may recover from the last run.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Recovery {
    /// Restart after loss of main power. Release the stall latch and late stops.
    pub cold: bool,
    /// Keep a saved contact cancellation and the last diagnostic note.
    pub keep_history: bool,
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
    /// Lifetime of contact cancellation and diagnostic notes.
    pub history: ColdHistory,
    /// Reset flags indicating a cold start on this board.
    pub power_mask: u32,
}

/// Independent watchdog reset flag shared by the STM32F1 and F4 families.
pub const WATCHDOG_RESET: u32 = 1 << 29;

impl Boot {
    /// Resolve image and entry from the product, and retention from its board.
    pub const fn for_product(product: &Product) -> Option<Self> {
        let loader = product.loader;
        let Some((entry, receiver)) = loader.handoff() else {
            return None;
        };
        let reset = product.board.reset;
        Some(Self {
            transfer: loader.transfer(),
            entry,
            receiver,
            history: match product.board.reservations.retention() {
                Retention::BackupRegisters => reset.history,
                Retention::StartupSram | Retention::None => ColdHistory::Lost,
            },
            power_mask: reset.power_mask,
        })
    }

    /// A physical power cycle clears a motor fault even if a separate
    /// supply preserved a contact stop that EEPROM never recorded.
    #[must_use]
    pub const fn recovery(self, flags: u32) -> Recovery {
        let cold = flags & self.power_mask != 0;
        Recovery {
            cold,
            keep_history: !cold || matches!(self.history, ColdHistory::Retained),
        }
    }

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

impl Target {
    /// A product with observed application bytes alone never selects a
    /// receiver, even when it uses the same reset flags as another board.
    pub const fn boot(self) -> Option<Boot> {
        Boot::for_product(self.product())
    }

    /// Native loader contract of the selected product.
    pub const fn loader(self) -> &'static Loader {
        self.product().loader
    }

    /// Container and installed-image contract used to compute 91:4.
    #[must_use]
    pub const fn transfer(self) -> Transfer {
        self.loader().transfer()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{BufferedModel, Hardware};

    #[test]
    fn cold_start_releases_stall_but_preserves_a_backed_contact_stop() {
        let cold = 1 << 27;
        for model in BufferedModel::all() {
            let boot = Target::Buffered(model).boot().unwrap();
            for flags in [0, WATCHDOG_RESET, 1 << 28] {
                assert_eq!(
                    boot.recovery(flags),
                    Recovery {
                        cold: false,
                        keep_history: true
                    }
                );
            }
            for flags in [cold, cold | WATCHDOG_RESET] {
                assert_eq!(
                    boot.recovery(flags),
                    Recovery {
                        cold: true,
                        keep_history: model.hardware() != Hardware::AcM6B01,
                    }
                );
            }
        }
        let brownout = 1 << 25;
        assert!(
            Target::Buffered(crate::Model::Mb3.expect_buffered())
                .boot()
                .unwrap()
                .recovery(brownout)
                .cold
        );
        assert!(
            !Target::Buffered(crate::Model::Meb1.expect_buffered())
                .boot()
                .unwrap()
                .recovery(brownout)
                .cold
        );
    }

    #[test]
    fn power_mask_only_qualifies_software_reset() {
        let board = Target::Buffered(crate::Model::Mb3.expect_buffered())
            .boot()
            .unwrap();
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
