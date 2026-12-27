//! 3H slot metadata and update entry. Clear the attempt record only after
//! verifying the byte flag in sector 2.
//! Only `enter` writes flash registers, and only for the sector 2 flag.
//! `running_version` reads the MSIG fields decoded by `crates/slot-image/src/lib.rs`.
//! `crates/link-service/src/version.rs` chooses what to report over MIIO 91:5.
use crate::flash_map;
/// Sector containing the mode flag.
pub const FLAG_SECTOR: u8 = 2;
/// Stock update request.
pub const FLAG_VALUE: u8 = 0x01;
/// Mode flag address.
pub const FLAG_ADDR: u32 = flash_map::MODE_FLAG.start;
const _: () = assert!(FLAG_ADDR == 0x0800_8000 && flash_map::MODE_FLAG.len == 0x4000);
const _: () = assert!(FLAG_VALUE != 0);
/// Decode plausible header fields without validating the image CRC.
#[must_use]
pub fn slot_info(header: &[u8]) -> Option<(u32, u32)> {
    let h = slot_image::header(header)?;
    if !(slot_image::MIN_LEN..=flash_map::SLOT_LAYOUT.max_len).contains(&h.len) || h.crc == 0 {
        return None;
    }
    Some((h.len, h.crc))
}
/// Read only the header bytes needed by the selected decoder.
#[cfg(feature = "hal")]
fn header<const N: usize>() -> [u8; N] {
    // SAFETY: both slot_image header lengths fit in the primary flash slot.
    core::array::from_fn(|i| unsafe {
        core::ptr::read_volatile((flash_map::PRIMARY_SLOT.start as *const u8).add(i))
    })
}

/// Read the running slot header from flash.
#[cfg(feature = "hal")]
pub fn running_slot() -> Option<(u32, u32)> {
    slot_info(&header::<{ slot_image::HEADER_LEN }>())
}
/// The version in the signature block of the running slot, when the image is signed.
#[cfg(feature = "hal")]
pub fn running_version() -> Option<(u16, u16, u16, u32)> {
    slot_image::signed_version(&header::<{ slot_image::SIGNED_HEADER_LEN }>())
}
#[cfg(feature = "hal")]
pub use super::identity::unique_id;

/// Mask interrupts with PRIMASK to prevent the deadline handler halting during erase,
/// stop the clock, write the flag, clear the boot-attempt record only when the flag reads
/// back and the flash reported no error, then reset regardless of the flash result. The
/// hardware gate still closes the fan clock.
#[cfg(feature = "hal")]
#[unsafe(export_name = "update_entry_enter")]
#[inline(never)]
pub fn enter() -> ! {
    cortex_m::interrupt::disable();
    crate::drivers::fan::emergency_stop();
    // However this ends, it is no stop that counts.
    #[cfg(target_os = "none")]
    crate::retained_state::note_stop(crate::retained_state::why::HAND_OVER);
    let written = {
        use embassy_stm32::pac::{FLASH, flash::vals::Psize};
        // Bounded wait: several seconds at the core clock (a few cycles per pass), well above
        // the erase time of a 16 KiB sector when the processor can execute.
        const WAIT_ITERATIONS: u32 = crate::clocks::SYSCLK_HZ;
        let wait = || {
            for _ in 0..WAIT_ITERATIONS {
                crate::drivers::watchdog::feed();
                if !FLASH.sr().read().bsy() {
                    return true;
                }
            }
            false
        };
        let mut ok = false;
        if wait() {
            FLASH.sr().write(|w| {
                w.set_operr(true);
                w.set_wrperr(true);
                w.set_pgaerr(true);
                w.set_pgperr(true);
                w.set_pgserr(true);
            });
            super::flash::write_unlock_keys();
            FLASH.cr().modify(|w| {
                w.set_ser(true);
                w.set_snb(FLAG_SECTOR);
                w.set_psize(Psize::PSIZE8);
            });
            FLASH.cr().modify(|w| w.set_strt(true));
            if wait() {
                FLASH.cr().modify(|w| w.set_ser(false));
                FLASH.cr().modify(|w| {
                    w.set_pg(true);
                    w.set_psize(Psize::PSIZE8);
                });
                // SAFETY: sector 2 is selected for the stock byte flag protocol.
                unsafe { core::ptr::write_volatile(FLAG_ADDR as *mut u8, FLAG_VALUE) };
                if wait() {
                    FLASH.cr().modify(|w| w.set_pg(false));
                    FLASH.cr().modify(|w| w.set_lock(true));
                    let sr = FLASH.sr().read();
                    // SAFETY: the flag address is mapped flash.
                    let flag = unsafe { core::ptr::read_volatile(FLAG_ADDR as *const u8) };
                    ok = super::flash::succeeded(sr) && flag == FLAG_VALUE;
                }
            }
        }
        ok
    };
    // A requested hand-over is not a failed start; give the next image its full attempts
    // (BOOT_ATTEMPT.md). If the flag did not take, the restart stays a counted attempt, so
    // repeated failures still reach the loader window.
    #[cfg(target_os = "none")]
    if written {
        crate::retained_state::clear_attempts();
    }
    #[cfg(not(target_os = "none"))]
    let _ = written;
    cortex_m::peripheral::SCB::sys_reset()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn plausible_headers() {
        assert_eq!(slot_info(&[]), None);
        assert_eq!(slot_info(&[0xff; 8]), None);
        let mut h = [0; 8];
        h[..4].copy_from_slice(&123u32.to_le_bytes());
        h[4..].copy_from_slice(&slot_image::MIN_LEN.to_le_bytes());
        assert_eq!(slot_info(&h), Some((slot_image::MIN_LEN, 123)));
        h[4..].copy_from_slice(&(flash_map::SLOT_LAYOUT.max_len + 1).to_le_bytes());
        assert_eq!(slot_info(&h), None);
    }
}
