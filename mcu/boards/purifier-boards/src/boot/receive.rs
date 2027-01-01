//! The Elite takes a new application itself, as its original firmware does. The file
//! goes into the upper half of the flash as it comes, with its header and checksums.
//! Only when all of it is there and right, a mark tells the loader. Until then the
//! application that runs is the one that starts again, whatever happens.
//!
//! What the loader does with file and mark has not been seen.
//!
//! Interrupts are masked and the fan stands. Nothing here returns.
use super::retained_state;
use crate::board::ACTIVE_TARGET;
use crate::board::wiring::{RADIO_UART, TIMEBASE};
use cortex_m::peripheral::SCB;
use embassy_stm32::pac::{FLASH, flash::vals::Psize};
use purifier_core::{
    boot::why,
    xmodem::{ACK, CAN, DATA, NAK, Received, Receiver, START},
};

const LOADER: &purifier_profiles::boot::Loader = ACTIVE_TARGET.loader();
/// Room for the file in sectors 6 and 7.
const STAGING: purifier_profiles::memory::Region =
    LOADER.staging().expect("missing update staging");
const AREA: u32 = STAGING.start;
const AREA_LEN: usize = STAGING.len as usize;
const AREA_SECTORS: [u8; 2] = super::flash::sectors(STAGING);
/// The mark, in a sector that is neither loader nor application.
const FLAG: purifier_profiles::memory::Region = LOADER.mark().expect("missing update flag sector");
const MARK: u32 = FLAG.start;
const MARK_SECTOR: u8 = super::flash::sectors::<1>(FLAG)[0];
const MARK_VALUE: u32 = 0xAAAA_AAAA;

const _: () = {
    let own = ACTIVE_TARGET.base();
    assert!(FLAG.end() <= own && own + ACTIVE_TARGET.payload_limit() as u32 <= AREA);
    assert!(ACTIVE_TARGET.payload_limit() + 12 <= AREA_LEN);
    // It goes out a word at a time.
    assert!(DATA.is_multiple_of(4));
};

/// Silence after which a block is asked for once more, and how often. These are the
/// original's: the sender knows them.
const QUIET_MS: u32 = 140;
const REQUESTS: u8 = 20;
/// The host's `ok` to `result "ready"`.
const OK_MS: u32 = 2000;
/// Lines in front of it that are something else.
const OTHER_LINES: u8 = 3;

/// Take a file and reset. With the right one behind the mark the loader has something
/// to do, in every other case this application starts again.
pub fn take_file() -> ! {
    cortex_m::interrupt::disable();
    retained_state::stop_fan();
    retained_state::note_stop(why::HAND_OVER);
    // An erase stands still for up to two seconds, also for the watchdog's food.
    crate::drivers::watchdog::extend_for_update();
    unlock();
    if no_mark()
        && AREA_SECTORS.into_iter().all(erase)
        && ready()
        && file().is_some_and(right)
        && mark()
    {
        retained_state::write_record(purifier_core::boot::encode(0));
    }
    SCB::sys_reset()
}

/// The mark of an earlier update goes before the area does: with it the loader could
/// take half a file for a whole one.
fn no_mark() -> bool {
    // SAFETY: mapped flash.
    let word = unsafe { (MARK as *const u32).read_volatile() };
    word == u32::MAX || erase(MARK_SECTOR)
}

/// Tell the host, and wait for its `ok`.
fn ready() -> bool {
    send(b"result \"ready\"\r");
    // Nobody listened during the erases and while this went out. What is there now cannot
    // be the answer yet.
    let mut response = Window::new(OK_MS);
    while response.byte(0).is_some() {}
    let mut line = [0; 5];
    let mut len = 0usize;
    let mut others = 0;
    while let Some(byte) = response.byte(OK_MS) {
        if byte != b'\r' {
            if let Some(place) = line.get_mut(len) {
                *place = byte;
            }
            len = len.saturating_add(1);
            continue;
        }
        match line.get(..len) {
            Some(b"ok") => return true,
            Some(b"error") => return false,
            // The end of something the host was still sending.
            _ if others < OTHER_LINES => others += 1,
            _ => return false,
        }
        len = 0;
    }
    false
}

/// Write what comes. The number of bytes, or None when it did not come to an end.
fn file() -> Option<usize> {
    let mut receiver = Receiver::new();
    let mut len = 0usize;
    let mut requests = 0;
    send(&[START]);
    // Allow the same initial wait and retry windows as a silent sender.
    // Only a new block advances the file. Noise and duplicates do not.
    const PROGRESS_MS: u32 = QUIET_MS * (REQUESTS as u32 + 1);
    let mut progress = Window::new(PROGRESS_MS);
    loop {
        let input = progress.byte(QUIET_MS);
        if progress.expired() {
            return give_up();
        }
        let answer = match input.map(|b| receiver.byte(b)) {
            Some(Received::More) => continue,
            Some(Received::Block) => {
                if len >= AREA_LEN || !program(AREA + len as u32, receiver.data()) {
                    return give_up();
                }
                len += DATA;
                requests = 0;
                progress = Window::new(PROGRESS_MS);
                ACK
            }
            Some(Received::Again) => ACK,
            Some(Received::End) => {
                send(&[ACK]);
                return Some(len);
            }
            Some(Received::Cancelled) => return None,
            quiet_or_bad => {
                if quiet_or_bad.is_some() {
                    // Let the rest of it pass.
                    while progress.byte(10).is_some() {}
                }
                receiver.quiet();
                if progress.expired() || requests >= REQUESTS {
                    return give_up();
                }
                requests += 1;
                NAK
            }
        };
        send(&[answer]);
    }
}

fn give_up() -> Option<usize> {
    send(&[CAN; 3]);
    None
}

/// Whether the flash holds a whole file with right checksums. The last block is filled
/// up, and nothing else may follow.
fn right(received: usize) -> bool {
    // SAFETY: mapped flash that nothing writes any more.
    let area = unsafe { core::slice::from_raw_parts(AREA as *const u8, received.min(AREA_LEN)) };
    let whole = area
        .get(4..8)
        .and_then(|w| w.try_into().ok())
        .map(u32::from_le_bytes)
        .and_then(|code| (code as usize).checked_add(12))
        .filter(|len| received.checked_sub(*len).is_some_and(|rest| rest < DATA))
        .and_then(|len| area.get(..len))
        .is_some_and(|file| ACTIVE_TARGET.verify(file).is_ok());
    if !whole {
        // The original says so until it is heard. Three times are enough to be read.
        for _ in 0..3 {
            send(b"mcu_boot fail\r");
            if Window::new(500).byte(500).is_some() {
                break;
            }
        }
    }
    whole
}

fn mark() -> bool {
    erase(MARK_SECTOR) && program(MARK, &MARK_VALUE.to_le_bytes())
}

const TICKS_PER_MS: u32 = (embassy_time::TICK_HZ / 1_000) as u32;

/// Poll the free-running timebase counter even while bytes arrive.
/// Elapsed time spans reads. Successful flash programming starts a new
/// window, so the counter need only cover the interval between UART polls.
struct Window {
    last: u16,
    remaining_ticks: u32,
}

impl Window {
    fn new(ms: u32) -> Self {
        Self {
            last: TIMEBASE.cnt().read() as u16,
            remaining_ticks: ms * TICKS_PER_MS,
        }
    }

    fn expired(&self) -> bool {
        self.remaining_ticks == 0
    }

    fn byte(&mut self, quiet_ms: u32) -> Option<u8> {
        let mut quiet_ticks = quiet_ms * TICKS_PER_MS;
        loop {
            let now = TIMEBASE.cnt().read() as u16;
            let elapsed = u32::from(now.wrapping_sub(self.last));
            self.last = now;
            self.remaining_ticks = self.remaining_ticks.saturating_sub(elapsed);
            if self.expired() {
                return None;
            }
            let status = RADIO_UART.sr().read();
            // The data read also clears an overrun from the erase.
            if status.rxne() || status.ore() {
                let byte = RADIO_UART.dr().read().0 as u8;
                if status.rxne() {
                    return Some(byte);
                }
            }
            crate::drivers::watchdog::feed();
            quiet_ticks = quiet_ticks.saturating_sub(elapsed);
            if quiet_ticks == 0 {
                return None;
            }
        }
    }
}

fn send(bytes: &[u8]) {
    for byte in bytes {
        while !RADIO_UART.sr().read().txe() {}
        RADIO_UART.dr().write(|w| w.0 = (*byte).into());
    }
    while !RADIO_UART.sr().read().tc() {}
}

fn unlock() {
    // The caches may hold what was there before.
    FLASH.acr().modify(|w| w.set_dcen(false));
    FLASH.acr().modify(|w| w.set_dcrst(true));
    FLASH.acr().modify(|w| w.set_dcrst(false));
    super::flash::unlock_if_locked();
}

/// Wait for the flash. A hang ends with the watchdog.
fn done() -> bool {
    while FLASH.sr().read().bsy() {}
    let sr = FLASH.sr().read();
    // Written as 1 to clear.
    FLASH.sr().write_value(sr);
    super::flash::succeeded(sr)
}

fn erase(sector: u8) -> bool {
    done();
    FLASH.cr().write(|w| {
        w.set_ser(true);
        w.set_snb(sector);
        w.set_psize(Psize::PSIZE32);
    });
    FLASH.cr().modify(|w| w.set_strt(true));
    let erased = done();
    FLASH.cr().write(|_| {});
    crate::drivers::watchdog::feed();
    erased
}

/// Program whole words and read them back.
fn program(at: u32, data: &[u8]) -> bool {
    FLASH.cr().write(|w| {
        w.set_pg(true);
        w.set_psize(Psize::PSIZE32);
    });
    let written = data
        .as_chunks::<4>()
        .0
        .iter()
        .zip((at..).step_by(4))
        .all(|(word, at)| {
            let word = u32::from_le_bytes(*word);
            // SAFETY: an erased word of a sector that holds neither loader nor application.
            unsafe { (at as *mut u32).write_volatile(word) };
            // SAFETY: the same word.
            done() && unsafe { (at as *const u32).read_volatile() } == word
        });
    FLASH.cr().write(|_| {});
    written
}
