//! 3H filter tag on I2C1. Read the UID, then, after the password v17 derives from
//! it ([`drv_clrc663::xiaomi::password`]), pages 4–7 (for the host, uninterpreted) and the
//! filter use stored on the tag (page 8, weighted seconds, as v17 reads it at `0x0800CE28`).
//!
//! The tag is read at start, every 300 running seconds (asked by `filter.rs`, as v17 checks it
//! after each 300 passes, `0x0800F478`) and, in addition to v17, when the filter door closes. The
//! reader answers only with its reset line (PB8) low; v17 pulses it high for 10 ms first.
use core::cell::Cell;
use embassy_stm32::gpio::Output;
use embassy_sync::blocking_mutex::{Mutex, raw::CriticalSectionRawMutex};
use embassy_sync::signal::Signal;
use embassy_time::{Delay, Timer};
use embedded_hal_async::i2c::I2c;

/// NTAG page holding the filter use.
pub const USE_PAGE: u8 = 8;
/// First of the four NTAG pages sent to the host as they are (maker, product, date, serial).
pub const INFO_PAGE: u8 = 4;

use purifier_sensors::rfid::{self, TagRead, WriteStatus};
/// The latest read, for the filter account.
pub static TAG: Signal<CriticalSectionRawMutex, TagRead> = Signal::new();
/// The latest read, for telemetry.
static LATEST: Mutex<CriticalSectionRawMutex, Cell<Option<TagRead>>> = Mutex::new(Cell::new(None));

/// The latest successful read, if any.
pub fn latest() -> Option<TagRead> {
    LATEST.lock(Cell::get)
}
static READ_NOW: Signal<CriticalSectionRawMutex, ()> = Signal::new();
/// The use the filter account holds for the tag it was seeded from: written back to page 8.
/// UID and use in weighted seconds.
type WriteBack = Option<([u8; 7], u32)>;
static WRITE_BACK: Mutex<CriticalSectionRawMutex, Cell<WriteBack>> = Mutex::new(Cell::new(None));

/// Read the tag again soon (the filter door closed).
pub fn request_read() {
    READ_NOW.signal(());
}

/// The account's use for the tag `uid`, to be written back at the next read, as v17 does for
/// the tag it already knows. Only for the tag whose stored use seeded the account.
pub fn note_use(uid: [u8; 7], use_s: u32) {
    WRITE_BACK.lock(|cell| cell.set(Some((uid, use_s))));
}

/// The filter was reset: write the zero use to the tag now, not at the next periodic read.
pub fn write_now() {
    READ_NOW.signal(());
}

/// Release the reader from reset, then read the tag at start and whenever asked.
pub async fn poll<B: I2c>(mut bus: B, mut reset: Output<'static>) -> ! {
    reset.set_high();
    Timer::after_millis(10).await;
    reset.set_low();
    Timer::after_millis(20).await;
    let mut reader = drv_clrc663::Clrc663::new(Delay);
    let mut errors = 0u32;
    let mut last: Option<TagRead> = None;
    loop {
        let target = WRITE_BACK.lock(Cell::get);
        match rfid::scan(
            &mut reader,
            &mut bus,
            protected,
            target.map(|(uid, value)| rfid::Update {
                uid,
                value,
                page: USE_PAGE,
            }),
        )
        .await
        {
            Ok((tag, status)) => {
                match status {
                    WriteStatus::Unchanged => {}
                    WriteStatus::Confirmed { stored, value } => {
                        defmt::info!("rfid: wrote use {} s to the tag (was {})", value, stored)
                    }
                    WriteStatus::Failed => defmt::warn!("rfid: writing the use to the tag failed"),
                }
                if last != Some(tag) {
                    defmt::info!(
                        "rfid: tag {=[u8]:02x} use={} pages={}",
                        tag.uid,
                        tag.use_s,
                        tag.pages.is_some()
                    );
                }
                last = Some(tag);
                LATEST.lock(|cell| cell.set(Some(tag)));
                TAG.signal(tag);
            }
            Err(e) => {
                errors = errors.saturating_add(1);
                if errors.is_power_of_two() {
                    match e {
                        drv_clrc663::Error::Bus(_) => defmt::warn!("rfid: no reader ({})", errors),
                        drv_clrc663::Error::Timeout => defmt::warn!("rfid: no tag ({})", errors),
                        drv_clrc663::Error::Rx(r) => {
                            defmt::warn!("rfid: reader error {=u8:02x} ({})", r, errors);
                        }
                        drv_clrc663::Error::Frame => defmt::warn!("rfid: bad answer ({})", errors),
                    }
                }
            }
        }
        READ_NOW.wait().await;
    }
}

/// Pages 4–7 and the stored use, after the password; both `None` when it is refused.
async fn protected<B: I2c>(
    reader: &mut drv_clrc663::Clrc663<Delay>,
    bus: &mut B,
    uid: &[u8; 7],
) -> (Option<[u8; 16]>, Option<u32>) {
    if drv_clrc663::ntag::pwd_auth(reader, bus, drv_clrc663::xiaomi::password(uid))
        .await
        .is_err()
    {
        return (None, None);
    }
    let pages = drv_clrc663::ntag::read(reader, bus, INFO_PAGE).await.ok();
    let use_s = match drv_clrc663::ntag::read(reader, bus, USE_PAGE).await {
        // v17 copies the page into its counter as stored, so the order is the core's
        // little-endian.
        Ok(block) => block
            .split_first_chunk::<4>()
            .map(|(w, _)| u32::from_le_bytes(*w)),
        Err(_) => None,
    };
    (pages, use_s)
}
