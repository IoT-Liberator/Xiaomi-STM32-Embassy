//! 3H update entry. Clear the attempt record only after verifying the sector 2 flag.
//! slot_identity.rs reads length and CRC for 91:4. The application supplies 91:5.
use crate::flash_map;
/// Sector containing the mode flag.
#[cfg(feature = "hal")]
pub const FLAG_SECTOR: u8 = super::flash::sectors::<1>(flash_map::MODE_FLAG)[0];
/// Stock update request.
pub const FLAG_VALUE: u8 = 0x01;
/// Mode flag address.
pub const FLAG_ADDR: u32 = flash_map::MODE_FLAG.start;
const _: () = assert!(FLAG_VALUE != 0);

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
    crate::retained_state::note_stop(purifier_core::boot::why::HAND_OVER);
    let written = {
        use embassy_stm32::pac::{FLASH, flash::vals::Psize};
        // Bounded wait: several seconds at the core clock (a few cycles per pass), well above
        // the erase time of a 16 KiB sector when the processor can execute.
        const WAIT_ITERATIONS: u32 = crate::clocks::CLOCKS.sys;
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
    // (docs/firmware/boot-attempt.md). If the flag did not take, the restart stays a counted attempt, so
    // repeated failures still reach the loader window.
    #[cfg(target_os = "none")]
    if written {
        crate::retained_state::write_record(purifier_core::boot::encode(0));
    }
    #[cfg(not(target_os = "none"))]
    let _ = written;
    cortex_m::peripheral::SCB::sys_reset()
}
