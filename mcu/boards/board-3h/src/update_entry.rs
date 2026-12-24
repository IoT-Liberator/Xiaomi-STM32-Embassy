//! Stock update entry. Clears the boot-attempt record once the sector 2 flag is verified.
//! S9 permits FLASH register writes only in `enter`, for the sector 2 flag.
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
/// Read the running slot header from flash.
#[cfg(feature = "hal")]
pub fn running_slot() -> Option<(u32, u32)> {
    let mut header = [0; slot_image::HEADER_LEN];
    for (i, byte) in header.iter_mut().enumerate() {
        // SAFETY: the primary slot is mapped flash and each byte is in its header.
        *byte = unsafe {
            core::ptr::read_volatile((flash_map::PRIMARY_SLOT.start as *const u8).add(i))
        };
    }
    slot_info(&header)
}
/// The version in the signature block of the running slot, when the image is signed.
#[cfg(feature = "hal")]
pub fn running_version() -> Option<(u16, u16, u16, u32)> {
    let mut header = [0; slot_image::SIGNED_HEADER_LEN];
    for (i, byte) in header.iter_mut().enumerate() {
        // SAFETY: the primary slot is mapped flash and each byte is in its header.
        *byte = unsafe {
            core::ptr::read_volatile((flash_map::PRIMARY_SLOT.start as *const u8).add(i))
        };
    }
    slot_image::signed_version(&header)
}
/// The 96-bit unique device id (RM0402 §31.1, at 0x1FFF_7A10), in address order.
#[cfg(feature = "hal")]
pub fn unique_id() -> [u8; 12] {
    const UID: usize = 0x1FFF_7A10;
    let mut id = [0; 12];
    for (i, byte) in id.iter_mut().enumerate() {
        // SAFETY: the unique id is read-only system memory, 12 bytes from UID.
        *byte = unsafe { core::ptr::read_volatile((UID as *const u8).add(i)) };
    }
    id
}
/// Mask interrupts with PRIMASK to prevent the deadline handler halting during erase,
/// stop the clock, write the flag, clear the boot-attempt record only when the flag reads
/// back and the flash reported no error, then reset regardless of the flash result. The
/// hardware gate still closes the fan clock.
#[cfg(feature = "hal")]
#[unsafe(export_name = "update_entry_enter")]
#[inline(never)]
pub fn enter() -> ! {
    cortex_m::interrupt::disable();
    crate::fan_clock::emergency_stop();
    // However this ends, it is no stop that counts.
    #[cfg(target_os = "none")]
    crate::boot_attempt::note_stop(crate::boot_attempt::why::HAND_OVER);
    let written = {
        use embassy_stm32::pac::{FLASH, flash::vals::Psize};
        // Bounded wait: several seconds at the core clock (a few cycles per pass), well above
        // the erase time of a 16 KiB sector when the processor can execute.
        const WAIT_ITERATIONS: u32 = crate::clocks::SYSCLK_HZ;
        let wait = || {
            for _ in 0..WAIT_ITERATIONS {
                crate::watchdog::feed();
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
            FLASH.keyr().write_value(0x4567_0123);
            FLASH.keyr().write_value(0xCDEF_89AB);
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
                    ok = !(sr.operr() || sr.wrperr() || sr.pgaerr() || sr.pgperr() || sr.pgserr())
                        && flag == FLAG_VALUE;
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
        crate::boot_attempt::clear_attempts();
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
