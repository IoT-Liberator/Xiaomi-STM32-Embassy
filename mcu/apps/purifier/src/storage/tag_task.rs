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

use super::{INFO_PAGE, USE_PAGE};
use purifier_sensors::rfid::{self, TagRead, WriteStatus};
/// The latest read, for the filter account.
pub static TAG: Signal<CriticalSectionRawMutex, TagRead> = Signal::new();
#[derive(Clone, Copy)]
struct Scan {
    generation: u32,
    enabled: bool,
    latest: Option<TagRead>,
}
static SCAN: Mutex<CriticalSectionRawMutex, Cell<Scan>> = Mutex::new(Cell::new(Scan {
    generation: 0,
    enabled: true,
    latest: None,
}));

/// A tag with a readable use counter from the current closed-door period.
pub fn latest() -> Option<TagRead> {
    observed().filter(|tag| tag.use_s.is_some())
}

/// Tag telemetry may include an identity whose use page could not be read.
pub fn observed() -> Option<TagRead> {
    SCAN.lock(|scan| scan.get().latest)
}

/// Discard the tag and any in-flight observation when the door opens.
pub fn invalidate() {
    let invalidated = SCAN.lock(|slot| {
        let scan = slot.get();
        if scan.enabled {
            slot.set(Scan {
                generation: scan.generation.wrapping_add(1),
                enabled: false,
                latest: None,
            });
        }
        scan.enabled
    });
    if invalidated {
        TAG.reset();
    }
}
static READ_NOW: Signal<CriticalSectionRawMutex, ()> = Signal::new();
/// The use the filter account holds for the tag it was seeded from: written back to page 8.
/// UID and use in weighted seconds.
type WriteBack = Option<([u8; 7], u32)>;
static WRITE_BACK: Mutex<CriticalSectionRawMutex, Cell<WriteBack>> = Mutex::new(Cell::new(None));

/// Read the tag again soon (the filter door closed).
pub fn request_read() {
    SCAN.lock(|scan| {
        scan.set(Scan {
            enabled: true,
            ..scan.get()
        })
    });
    READ_NOW.signal(());
}

/// Mirror the account's write target. An unassociated account has no target.
pub fn note_use(target: WriteBack) {
    WRITE_BACK.lock(|cell| cell.set(target));
}

/// Request an early scan and write-back for the matching tag behind the closed door.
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
        let scan = SCAN.lock(Cell::get);
        if !scan.enabled {
            READ_NOW.wait().await;
            continue;
        }
        let target = WRITE_BACK.lock(Cell::get);
        let result = rfid::scan(
            &mut reader,
            &mut bus,
            async |reader, bus, uid| {
                let reading = protected(reader, bus, uid).await;
                if same_scan(scan.generation) {
                    reading
                } else {
                    (None, None)
                }
            },
            target.map(|(uid, value)| rfid::Update {
                uid,
                value,
                page: USE_PAGE,
            }),
        )
        .await;
        if !same_scan(scan.generation) {
            READ_NOW.wait().await;
            continue;
        }
        match result {
            Ok((tag, status)) => {
                // A different UID revokes the old write target even if we
                // could not authenticate it or read its use page.
                WRITE_BACK.lock(|cell| {
                    if cell.get().is_some_and(|(uid, _)| uid != tag.uid) {
                        cell.set(None);
                    }
                });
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
                publish(Some(tag));
                TAG.signal(tag);
            }
            Err(e) => {
                publish(None);
                TAG.reset();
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

fn same_scan(generation: u32) -> bool {
    SCAN.lock(|scan| scan.get().generation == generation)
}

fn publish(latest: Option<TagRead>) {
    SCAN.lock(|scan| {
        scan.set(Scan {
            latest,
            ..scan.get()
        })
    });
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
