//! Native image locations and handoff protocols. See products/purifier/memory.rs
//! for the memory regions resolved from this contract. An observed application
//! limit constrains what may be packed. It does not qualify any flash erase.
//! `mcu/xtask/src/purifier.rs` packs these native formats from ELF load
//! data. `mcu/xtask/src/package.rs` verifies the separate distribution envelope.
//!
//! The installed slot origin includes its native header. Adding header_bytes()
//! gives the native program origin, where a called reset enters via the early
//! vectors. The runtime vectors follow that table for this startup contract.
//! See products/purifier/memory.rs for resolved regions. The build size budget
//! is a separate constraint and does not specify the physical end of the slot.
use super::{Entry, Receiver, Transfer};
use processors::memory::{Bank, Region};

const KIB: u32 = 1024;

/// Flash occupied by a native image, including a header only if installed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Loader {
    /// Installed bytes, excluding transport-only prefixes and checksums.
    pub application: Region,
    mechanism: Mechanism,
}

/// Only a verified receiver declares an address to write.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Mechanism {
    SlotFlag {
        loader: Region,
        mark: Region,
        staging: Region,
        header: u32,
    },
    Application {
        mark: Region,
        staging: Region,
    },
    PageMark {
        mark: Region,
    },
    Observed,
}

/// The early vector table follows the 512-byte native slot header.
/// Word 0 is the initial SP. The loader calls the reset entry at word 1.
/// Staging occupies the final two sectors.
pub const XIAOMI_NATIVE_SLOT: Loader = Loader {
    application: Region::new(0x0800_c000, 208 * KIB),
    mechanism: Mechanism::SlotFlag {
        loader: Region::new(0x0800_0000, 32 * KIB),
        mark: Region::new(0x0800_8000, 16 * KIB),
        staging: Region::new(0x0804_0000, 256 * KIB),
        header: 512,
    },
};

/// The application receives the prefixed transfer in sectors 6 and 7.
/// The mark is in sector 1. The subsequent loader behaviour is unobserved.
pub const APPLICATION_RECEIVER: Loader = Loader {
    application: Region::new(0x0800_8000, 224 * KIB),
    mechanism: Mechanism::Application {
        mark: Region::new(0x0800_4000, 16 * KIB),
        staging: Region::new(0x0804_0000, 256 * KIB),
    },
};

/// Padded transfer starting 32 KiB into flash. Mark the preceding page.
pub const PAGE_MARK_32K: Loader = Loader {
    application: Region::new(0x0800_8000, 227_324),
    mechanism: Mechanism::PageMark {
        mark: Region::new(0x0800_7800, 2 * KIB),
    },
};

/// Padded transfer starting 8 KiB into flash. The final padding byte is
/// included in the running checksum, outside the aligned linker extent.
pub const PAGE_MARK_8K: Loader = Loader {
    application: Region::new(0x0800_2000, 236_689),
    mechanism: Mechanism::PageMark {
        mark: Region::new(0x0807_f800, 2 * KIB),
    },
};

/// Observed Cortex-M0 application extent. No loader, spare partition or
/// update-entry address is assumed.
pub const OBSERVED_APPLICATION_ONLY: Loader = Loader {
    application: Region::new(stm32f0_wiring::STOCK_APPLICATION_BASE, 56_316),
    mechanism: Mechanism::Observed,
};

/// Placement required by the three current Xiaomi internal-flash formats.
pub(crate) struct InternalFlashImage {
    /// Installed range including the native header, if present.
    pub installed: Region,
    /// File-backed load address range. Transport framing has no address here.
    pub program: Region,
}

#[derive(Clone, Copy)]
enum FlashOwner {
    InstalledApplication,
    Caller,
    UpdateMark,
    Staging,
}

impl FlashOwner {
    const fn check(self, banks: &[Bank], region: Region) {
        if !Bank::contains_flash(banks, region) {
            match self {
                Self::InstalledApplication => {
                    panic!("loader region outside processor flash: installed application")
                }
                Self::Caller => panic!("loader region outside processor flash: caller"),
                Self::UpdateMark => panic!("loader region outside processor flash: update mark"),
                Self::Staging => panic!("loader region outside processor flash: staging"),
            }
        }
    }
}

/// Startup record owned by the loader's called-entry ABI.
pub(crate) struct CallRecord {
    pub bytes: u32,
    pub stack_alignment: u32,
}

impl Loader {
    /// Select placement from the native codec rather than the processor's
    /// boot or RAM policy. All existing codecs require a flat flash image.
    pub(crate) const fn image(self, banks: &[Bank]) -> InternalFlashImage {
        match self.transfer() {
            Transfer::Slot | Transfer::LengthPrefixed | Transfer::Padded => {
                self.internal_flash_image(banks)
            }
        }
    }

    const fn internal_flash_image(self, banks: &[Bank]) -> InternalFlashImage {
        let regions = [
            (FlashOwner::InstalledApplication, Some(self.application)),
            (FlashOwner::Caller, self.caller()),
            (FlashOwner::UpdateMark, self.mark()),
            (FlashOwner::Staging, self.staging()),
        ];
        let mut i = 0;
        while i < regions.len() {
            let (owner, region) = regions[i];
            if let Some(region) = region {
                owner.check(banks, region);
                let mut j = 0;
                while j < i {
                    if let Some(other) = regions[j].1 {
                        assert!(!region.overlaps(other), "overlapping loader regions");
                    }
                    j += 1;
                }
            }
            i += 1;
        }
        let header = self.header_bytes();
        assert!(
            header < self.application.len,
            "native header exhausts application storage"
        );
        InternalFlashImage {
            installed: self.application,
            program: Region::new(
                self.application.start + header,
                self.application.len - header,
            ),
        }
    }

    /// Transfer codec. Only the loader determines which transport bytes remain.
    pub const fn transfer(self) -> Transfer {
        match self.mechanism {
            Mechanism::SlotFlag { .. } => Transfer::Slot,
            Mechanism::Application { .. } => Transfer::LengthPrefixed,
            Mechanism::PageMark { .. } | Mechanism::Observed => Transfer::Padded,
        }
    }

    /// The observed-only application has no qualified loader entry protocol.
    pub const fn handoff(self) -> Option<(Entry, Receiver)> {
        match self.mechanism {
            Mechanism::SlotFlag { .. } => Some((Entry::Call, Receiver::SlotFlag)),
            Mechanism::Application { .. } => Some((Entry::Reset, Receiver::Application)),
            Mechanism::PageMark { .. } => Some((Entry::Reset, Receiver::PageMark)),
            Mechanism::Observed => None,
        }
    }

    /// Called reset reserves its attempt word in a 16-byte area above the
    /// stack. The runtime can share the area for SRAM history.
    pub(crate) const fn call_record(self) -> Option<CallRecord> {
        match self.mechanism {
            Mechanism::SlotFlag { .. } => Some(CallRecord {
                bytes: 4 * core::mem::size_of::<u32>() as u32,
                stack_alignment: 8,
            }),
            Mechanism::Application { .. } | Mechanism::PageMark { .. } | Mechanism::Observed => {
                None
            }
        }
    }

    /// Header retained in the installed application region.
    pub const fn header_bytes(self) -> u32 {
        match self.mechanism {
            Mechanism::SlotFlag { header, .. } => header,
            _ => 0,
        }
    }

    /// The native slot has a staging copy threshold and word alignment.
    /// The padded codec fills its fixed-size region when the image is sealed.
    pub const fn packed_program_len(self, linked_bytes: u32) -> u32 {
        match self.mechanism {
            Mechanism::SlotFlag { header, .. } => {
                let total = header + linked_bytes;
                let padded = if total < slot_image::MIN_LEN {
                    slot_image::MIN_LEN
                } else {
                    total
                };
                padded.next_multiple_of(4) - header
            }
            _ => linked_bytes,
        }
    }

    /// Bootloader vectors to restore when returning to the caller.
    pub const fn caller(self) -> Option<Region> {
        match self.mechanism {
            Mechanism::SlotFlag { loader, .. } => Some(loader),
            _ => None,
        }
    }

    /// Update flag erase unit, if a write protocol is known.
    pub const fn mark(self) -> Option<Region> {
        match self.mechanism {
            Mechanism::SlotFlag { mark, .. }
            | Mechanism::Application { mark, .. }
            | Mechanism::PageMark { mark } => Some(mark),
            Mechanism::Observed => None,
        }
    }

    /// Region receiving the complete file before the next reset.
    pub const fn staging(self) -> Option<Region> {
        match self.mechanism {
            Mechanism::SlotFlag { staging, .. } | Mechanism::Application { staging, .. } => {
                Some(staging)
            }
            _ => None,
        }
    }
}
