//! 3H memory regions shared by the linker checks, loader handoff and slot packer.
/// A contiguous flash region.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Region {
    /// Start address.
    pub start: u32,
    /// Length in bytes.
    pub len: u32,
}
impl Region {
    /// Exclusive end address.
    pub const fn end(&self) -> u32 {
        self.start + self.len
    }
    /// Whether the complete range fits in this region.
    pub const fn contains(&self, start: u32, len: u32) -> bool {
        match (start.checked_add(len), self.start.checked_add(self.len)) {
            (Some(end), Some(region_end)) => start >= self.start && end <= region_end,
            _ => false,
        }
    }
}
/// MCU RAM.
pub const RAM: Region = Region {
    start: 0x2000_0000,
    len: 256 * 1024,
};
/// RAM available to linker sections.
pub const LINKED_RAM_LEN: u32 = RAM.len - super::retained_state::RECORD_RESERVED;
/// Stock bootloader.
pub const BOOTLOADER: Region = Region {
    start: 0x0800_0000,
    len: 32 * 1024,
};
/// Stock mode flag sector.
pub const MODE_FLAG: Region = Region {
    start: 0x0800_8000,
    len: 16 * 1024,
};
/// Primary image slot, including header.
pub const PRIMARY_SLOT: Region = Region {
    start: 0x0800_c000,
    len: 208 * 1024,
};
/// Stock image header length.
pub const APP_HEADER_LEN: u32 = 512;
/// Start of the application image: the vector table the stock bootloader selects. It is
/// the start-up-only table (`EARLY` in `memory.x`).
pub const APP_BASE: u32 = 0x0800_c200;
/// Space reserved for the start-up table: one VTOR alignment unit.
pub const EARLY_VECTORS_LEN: u32 = 512;
/// Run-time vector table and code (`FLASH` in `memory.x`).
pub const RUNTIME_BASE: u32 = APP_BASE + EARLY_VECTORS_LEN;

/// Layout of a bootable primary slot image.
pub const SLOT_LAYOUT: slot_image::Layout = slot_image::Layout {
    slot_base: PRIMARY_SLOT.start,
    vector_offset: APP_BASE - PRIMARY_SLOT.start,
    max_len: PRIMARY_SLOT.len,
    ram: 0x2000_0000..0x2004_0000,
};
/// Stock staging slot.
pub const STAGING_SLOT: Region = Region {
    start: 0x0804_0000,
    len: 256 * 1024,
};
/// Maximum release application size. The primary slot holds 207.5 KiB after the
/// header; the budget keeps 7.5 KiB of it free.
pub const APP_SIZE_BUDGET: u32 = 200 * 1024;
const _: () = assert!(APP_SIZE_BUDGET <= PRIMARY_SLOT.len - APP_HEADER_LEN);
const _: () = assert!(
    BOOTLOADER.end() == MODE_FLAG.start
        && MODE_FLAG.end() == PRIMARY_SLOT.start
        && PRIMARY_SLOT.end() == STAGING_SLOT.start
);
const _: () =
    assert!(BOOTLOADER.len + MODE_FLAG.len + PRIMARY_SLOT.len + STAGING_SLOT.len == 512 * 1024);
const _: () = assert!(APP_BASE == PRIMARY_SLOT.start + APP_HEADER_LEN);
// VTOR takes addresses aligned to the table size rounded up to a power of two (512).
const _: () = assert!(APP_BASE.is_multiple_of(512) && RUNTIME_BASE.is_multiple_of(512));
