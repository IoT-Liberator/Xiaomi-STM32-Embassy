//! Hand over to the original loader. On the boards with a GD32 the way their original firmware
//! does: erase one page, write a mark there and reset.
//!
//! On one 4 Pro the loader then took the original image. Its content is not known,
//! so what follows a power cut between erase and write stays open.
#[cfg(not(feature = "f412"))]
mod way {
    use super::super::{Kind, identify::kind, start};
    use core::ptr;
    use cortex_m::peripheral::SCB;
    use embassy_stm32::pac::FLASH;
    use purifier_core::boot::{encode, why};

    /// The last page below the application's vector table, on Smartmi the last one of the
    /// flash. On the 3H the mark is at the application's first address; here that would
    /// erase the vectors.
    const fn page(kind: Kind) -> u32 {
        match kind {
            Kind::Za1 => 0x0807_f800,
            _ => 0x0800_7800,
        }
    }
    /// The page is neither in our own image, whatever its size, nor in the vectors.
    const _: () = {
        use slot_image::product::Target;
        let za1 = Target::Za1.base() + Target::Za1.payload_limit() as u32;
        assert!(page(Kind::Za1) >= za1);
        assert!(page(Kind::Vb4) + 0x800 <= Target::Vb4.base());
    };
    const MARK: [u16; 2] = [0xff01, 0xffff];
    const WAIT: usize = 20_000_000;

    fn ready() -> bool {
        (0..WAIT).any(|_| !FLASH.sr().read().bsy())
    }

    fn write_mark() -> bool {
        let page = page(kind());
        if !ready() {
            return false;
        }
        if FLASH.cr().read().lock() {
            FLASH.keyr().write_value(0x4567_0123);
            FLASH.keyr().write_value(0xcdef_89ab);
        }
        // Written as 1 to clear.
        FLASH.sr().write(|w| {
            w.set_pgerr(true);
            w.set_wrprterr(true);
            w.set_eop(true);
        });
        FLASH.cr().modify(|w| w.set_per(true));
        FLASH.ar().write(|w| w.set_far(page));
        FLASH.cr().modify(|w| w.set_strt(true));
        let erased = ready();
        FLASH.cr().modify(|w| w.set_per(false));
        if !erased {
            return false;
        }
        FLASH.cr().modify(|w| w.set_pg(true));
        for (i, half) in MARK.iter().enumerate() {
            // SAFETY: an erased half-word of the page selected above.
            unsafe { ptr::write_volatile((page as *mut u16).add(i), *half) };
            if !ready() {
                return false;
            }
        }
        FLASH.cr().modify(|w| w.set_pg(false));
        FLASH.cr().modify(|w| w.set_lock(true));
        let sr = FLASH.sr().read();
        // SAFETY: mapped flash.
        let word = unsafe { ptr::read_volatile(page as *const u32) };
        !sr.pgerr() && !sr.wrprterr() && word == 0xffff_ff01
    }

    /// Stop the fan, leave the mark and reset. On request, only a mark that reads
    /// back ends the count of failed starts. After three failed starts the count
    /// has already begun again: without the mark, three more starts follow. Runs
    /// before RAM is initialised too. The erase takes up to 0.2 s of the watchdog's
    /// 3 s, whatever the clock.
    pub fn enter() -> ! {
        cortex_m::interrupt::disable();
        start::stop_fan();
        start::note_stop(why::HAND_OVER);
        if write_mark() {
            start::write_record(encode(0));
        }
        SCB::sys_reset()
    }
}
#[cfg(feature = "f412")]
mod way {
    //! 3H and the 4 with an STM32 have the same loader: one byte in the sector below the
    //! program asks for a file. The Elite's loader takes nothing itself.
    use super::super::{Kind, identify::kind, start};
    use cortex_m::peripheral::SCB;
    use embassy_stm32::pac::{FLASH, flash::vals::Psize};
    use purifier_core::boot::{encode, why};
    use slot_image::product::Target;

    const SECTOR: u8 = 2;
    const FLAG: u32 = 0x0800_8000;
    const _: () = assert!(FLAG + 0x4000 <= Target::Mb5a.base() - 0x200);
    /// Several seconds, and the watchdog is fed.
    const WAIT: usize = 20_000_000;

    /// Length and CRC in the head of the running file.
    pub(in super::super) fn running_slot() -> (u32, u32) {
        let head = (Target::Mb5a.base() - 0x200) as *const u32;
        // SAFETY: mapped flash.
        unsafe { (head.add(1).read_volatile(), head.read_volatile()) }
    }

    /// The version in the signature of the running file, when it has one.
    #[must_use]
    pub fn signed_version() -> Option<(u16, u16, u16, u32)> {
        if kind() == Kind::Meb1 {
            return None;
        }
        let head = (Target::Mb5a.base() - 0x200) as *const u8;
        // SAFETY: mapped flash.
        let bytes: [u8; slot_image::SIGNED_HEADER_LEN] =
            core::array::from_fn(|n| unsafe { head.add(n).read_volatile() });
        slot_image::signed_version(&bytes)
    }

    fn done() -> bool {
        (0..WAIT).any(|_| {
            start::feed_watchdog();
            !FLASH.sr().read().bsy()
        })
    }

    fn write_flag() -> bool {
        if !done() {
            return false;
        }
        // Written as 1 to clear.
        FLASH.sr().write_value(FLASH.sr().read());
        if FLASH.cr().read().lock() {
            FLASH.keyr().write_value(0x4567_0123);
            FLASH.keyr().write_value(0xCDEF_89AB);
        }
        FLASH.cr().write(|w| {
            w.set_ser(true);
            w.set_snb(SECTOR);
            w.set_psize(Psize::PSIZE8);
        });
        FLASH.cr().modify(|w| w.set_strt(true));
        if !done() {
            return false;
        }
        FLASH.cr().write(|w| {
            w.set_pg(true);
            w.set_psize(Psize::PSIZE8);
        });
        // SAFETY: an erased byte of the sector selected above.
        unsafe { (FLAG as *mut u8).write_volatile(1) };
        let written = done();
        FLASH.cr().write(|w| w.set_lock(true));
        let sr = FLASH.sr().read();
        let bad = sr.operr() || sr.wrperr() || sr.pgaerr() || sr.pgperr() || sr.pgserr();
        // SAFETY: mapped flash.
        written && !bad && unsafe { (FLAG as *const u8).read_volatile() } == 1
    }

    /// Stop the fan, ask the loader for a file and reset. Only a flag that reads back
    /// ends the count of failed starts. Runs before RAM is initialised too. On the Elite
    /// everything stays still: its loader is not known to have a way back.
    pub fn enter() -> ! {
        cortex_m::interrupt::disable();
        start::stop_fan();
        if kind() == Kind::Meb1 {
            start::halt()
        }
        start::note_stop(why::HAND_OVER);
        if write_flag() {
            start::write_record(encode(0));
        }
        SCB::sys_reset()
    }
}
pub use way::enter;
#[cfg(feature = "f412")]
pub(super) use way::running_slot;
#[cfg(feature = "f412")]
pub use way::signed_version;
