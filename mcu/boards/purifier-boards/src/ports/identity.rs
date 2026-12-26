//! Identity and version fields reported to the host.
use super::start;

/// Why the controller started, in the numbers of the original firmware: 0 power
/// or the reset pin, 1 software, 3 a watchdog. Call it once per start.
#[must_use]
pub fn take_reset_cause() -> u8 {
    const POWER: u32 = 1 << 27;
    const SOFTWARE: u32 = 1 << 28;
    const WATCHDOG: u32 = 3 << 29;
    let flags = start::reset_flags();
    if flags & WATCHDOG != 0 {
        3
    } else if flags & POWER == 0 && flags & SOFTWARE != 0 {
        1
    } else {
        0
    }
}

/// The unique ID of the controller, in address order.
#[must_use]
pub fn unique_id() -> [u8; 12] {
    const AT: usize = if cfg!(feature = "meb1") {
        0x1FFF_7A10
    } else {
        0x1FFF_F7E8
    };
    // SAFETY: twelve bytes of read-only system memory from AT.
    core::array::from_fn(|i| unsafe { core::ptr::read_volatile((AT as *const u8).add(i)) })
}

/// Length and CRC-32 of the running application, as its transfer file has them:
/// the program with its padding, without the file's own checksums.
#[must_use]
pub fn program(target: slot_image::product::Target) -> (u32, u32) {
    unsafe extern "C" {
        static __sidata: u32;
        static __sdata: u32;
        static __edata: u32;
    }
    let at = |symbol: *const u32| symbol as usize;
    let used = at(&raw const __sidata)
        .wrapping_add(at(&raw const __edata))
        .wrapping_sub(at(&raw const __sdata))
        .wrapping_sub(target.base() as usize);
    let len = target.program_len(used);
    // SAFETY: flash from the application's base to the end of its region, which
    // nothing writes while it runs.
    let bytes = unsafe { core::slice::from_raw_parts(target.base() as *const u8, len) };
    let mut crc = slot_image::Crc::new();
    crc.update(bytes);
    (len as u32, crc.finish())
}
