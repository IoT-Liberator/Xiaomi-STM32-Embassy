//! Hand over to the loader of 4, 4 Pro and Smartmi, the way their original firmware
//! does: erase one page, write a mark there and reset.
//!
//! On one 4 Pro the loader then took the original image. Its content is not known,
//! so what follows a power cut between erase and write stays open.
use super::retained_state;
use core::ptr;
use cortex_m::peripheral::SCB;
use embassy_stm32::pac::FLASH;
use purifier_core::boot::{encode, why};

/// The loader owns one entire erase page. The selected PAC supplies
/// its erase geometry. The loader declaration supplies its location.
const PAGE: u32 = {
    use embassy_stm32::flash::BANK1_REGION;
    let page = crate::board::ACTIVE_TARGET
        .loader()
        .mark()
        .expect("page-mark update requires a reserved erase page");
    assert!(page.len == BANK1_REGION.erase_size && page.start.is_multiple_of(page.len));
    page.start
};
const MARK: [u16; 2] = [0xff01, 0xffff];
const WAIT: usize = 20_000_000;

fn ready() -> bool {
    (0..WAIT).any(|_| !FLASH.sr().read().bsy())
}

fn write_mark() -> bool {
    if !ready() {
        return false;
    }
    super::flash::unlock_if_locked();
    // Written as 1 to clear.
    FLASH.sr().write(|w| {
        w.set_pgerr(true);
        w.set_wrprterr(true);
        w.set_eop(true);
    });
    FLASH.cr().modify(|w| w.set_per(true));
    FLASH.ar().write(|w| w.set_far(PAGE));
    FLASH.cr().modify(|w| w.set_strt(true));
    let erased = ready();
    FLASH.cr().modify(|w| w.set_per(false));
    if !erased {
        return false;
    }
    FLASH.cr().modify(|w| w.set_pg(true));
    for (i, half) in MARK.iter().enumerate() {
        // SAFETY: an erased half-word of the page selected above.
        unsafe { ptr::write_volatile((PAGE as *mut u16).add(i), *half) };
        if !ready() {
            return false;
        }
    }
    FLASH.cr().modify(|w| w.set_pg(false));
    FLASH.cr().modify(|w| w.set_lock(true));
    let sr = FLASH.sr().read();
    // SAFETY: mapped flash.
    let word = unsafe { ptr::read_volatile(PAGE as *const u32) };
    !sr.pgerr() && !sr.wrprterr() && word == 0xffff_ff01
}

/// Stop the fan, leave the mark and reset. On request, only a mark that reads
/// back ends the count of failed starts. After three failed starts the count
/// has already begun again: without the mark, three more starts follow. Runs
/// before RAM is initialised too. The erase takes up to 0.2 s of the watchdog's
/// 3 s, whatever the clock.
pub fn enter() -> ! {
    cortex_m::interrupt::disable();
    retained_state::stop_fan();
    retained_state::note_stop(why::HAND_OVER);
    if write_mark() {
        retained_state::write_record(encode(0));
    }
    SCB::sys_reset()
}
