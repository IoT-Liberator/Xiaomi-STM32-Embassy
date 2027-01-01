//! One reader task for the filter tag. The filter account requests a scan
//! after closing the door and when a write is due. Only the matching tag
//! in the same closed-door interval may receive the pending write.
//! `filter/mod.rs` maps the full accounting flow. The optional EEPROM mirror
//! consumes reconciled records in `storage/filter_mirror.rs`.
use core::cell::Cell;
use embassy_stm32::gpio::Output;
use embassy_sync::blocking_mutex::{Mutex, raw::CriticalSectionRawMutex};
use embassy_sync::signal::Signal;
use embassy_time::{Delay, Timer};
use embedded_hal_async::i2c::I2c;
use purifier_profiles::sensors::{RfidProbe, RfidReader};

use super::{INFO_PAGE, USE_PAGE};
use purifier_sensors::rfid::{self, TagRead, Update, WriteIntent, WriteStatus};
/// The latest read, for the filter account.
static TAG: Signal<CriticalSectionRawMutex, TagRead> = Signal::new();
#[derive(Clone, Copy)]
struct Scan {
    generation: u32,
    /// Only a scan that has not attempted a write may carry this across a retry.
    pending: Option<Update>,
    retrying: bool,
    enabled: bool,
    latest: Option<TagRead>,
    /// A valid counter was read in this closed-door interval.
    known: bool,
}
static SCAN: Mutex<CriticalSectionRawMutex, Cell<Scan>> = Mutex::new(Cell::new(Scan {
    generation: 0,
    pending: None,
    retrying: false,
    enabled: true,
    latest: None,
    known: false,
}));

/// UID telemetry remains available if a wear page failed. Only a
/// usable reading paired with the current account permits an adjustment.
pub fn observation(app: &purifier::Appliance) -> Option<link_service::FilterTag> {
    let tag = SCAN.lock(|scan| scan.get().latest)?;
    Some(link_service::FilterTag {
        uid: tag.uid,
        pages: tag.pages,
        use_readable: tag.use_s.is_some_and(|seconds| seconds != u32::MAX)
            && app.tag_known()
            && app
                .link()
                .model_state
                .tag
                .is_some_and(|current| current.uid == tag.uid),
    })
}

/// Discard the tag and any in-flight observation when the door opens.
pub fn invalidate() {
    let invalidated = SCAN.lock(|slot| {
        let scan = slot.get();
        if scan.enabled {
            slot.set(Scan {
                generation: scan.generation.wrapping_add(1),
                enabled: false,
                pending: None,
                retrying: false,
                latest: None,
                known: false,
            });
        }
        scan.enabled
    });
    if invalidated {
        TAG.reset();
        MISSING.reset();
    }
}
static READ_NOW: Signal<CriticalSectionRawMutex, ()> = Signal::new();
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

/// A command supersedes any queued observation or in-flight scan. The
/// transfer still checks the UID and door generation after the page read.
fn schedule(target: Option<([u8; 7], u32)>, intent: WriteIntent) {
    SCAN.lock(|slot| {
        let mut scan = slot.get();
        if intent == WriteIntent::Explicit {
            scan.generation = scan.generation.wrapping_add(1);
            TAG.reset();
        }
        scan.retrying = false;
        scan.pending = target.map(|(uid, value)| Update {
            uid,
            value,
            page: USE_PAGE,
            intent,
        });
        slot.set(scan);
    });
}

static MISSING: Signal<CriticalSectionRawMutex, ()> = Signal::new();

/// The control task alone changes the account. A fresh request supersedes
/// a pending write if the host adjusts the hours during a scan.
pub(crate) fn read(app: &mut purifier::Appliance) {
    if MISSING.try_take().is_some() && !app.tag_known() {
        app.tag_missing();
    }
    if let Some(tag) = TAG.try_take() {
        if let Some(seconds) = tag.use_s {
            app.tag_read(tag.uid, seconds);
            if let Some(pages) = tag.pages {
                app.tag_pages(pages);
            }
        } else if app
            .link_mut()
            .model_state
            .tag
            .is_some_and(|old| old.uid != tag.uid)
        {
            // An unreadable replacement cannot inherit the prior UID's authority.
            app.tag_missing();
        }
    }
}

/// The control pass has processed operations in the current door interval.
pub(crate) fn submit(app: &mut purifier::Appliance, open: bool) {
    if !open && app.take_scan() {
        schedule(app.pending_tag_write(), app.tag_write_intent());
        app.tag_written();
        request_read();
    }
}

/// The alternate reader has inverse reset polarity and another
/// register map. Leave it in reset without issuing CLRC663 writes.
async fn start<B: I2c>(bus: &mut B, reader: RfidReader, reset: &mut Output<'static>) {
    let address = reader.route.address;
    let alternate = matches!(
        reader.probe,
        RfidProbe::AlternateResetLowThenClrc663ResetHigh
    );
    if alternate {
        reset.set_low();
        Timer::after_millis(10).await;
    }
    reset.set_high();
    Timer::after_millis(10).await;
    if alternate {
        let version = drv_clrc663::Clrc663::with_address(Delay, address)
            .read(bus, 0x37)
            .await
            .ok();
        if product_inputs::reader(reader.probe, version, None) == product_inputs::Reader::Alternate
        {
            reset.set_low();
            core::future::pending::<()>().await;
        }
    }
    reset.set_low();
    Timer::after_millis(20).await;
    // The full EEPROM read overlaps the GPIO pulse. Only the I2C probe
    // must wait. The alternate-reader board loads its prefix before spawn.
    super::BUS_READY.wait().await;
    loop {
        for attempt in 0..2 {
            if attempt != 0 {
                pulse_reset(reset).await;
            }
            let id = drv_clrc663::Clrc663::with_address(Delay, address)
                .read(bus, drv_clrc663::reg::VERSION)
                .await
                .ok();
            if product_inputs::reader(reader.probe, None, id) == product_inputs::Reader::Clrc663 {
                return;
            }
        }
        MISSING.signal(());
        let _ =
            embassy_time::with_timeout(embassy_time::Duration::from_secs(5), READ_NOW.wait()).await;
    }
}

async fn pulse_reset(reset: &mut Output<'static>) {
    reset.set_high();
    Timer::after_millis(10).await;
    reset.set_low();
    Timer::after_millis(20).await;
}

#[embassy_executor::task]
pub async fn reader(
    shared: &'static crate::runtime::shared_bus::SharedBus,
    mut reset: Output<'static>,
) {
    // The attachment is fixed before startup. Do not retain a second copy
    // of its probe strategy and address in the task across every await.
    let Some(binding) = (const { crate::MODEL.product().board.rfid_reader() }) else {
        return;
    };
    let mut bus = purifier_sensors::bus::Shared(shared);
    start(&mut bus, binding, &mut reset).await;
    let mut reader = drv_clrc663::Clrc663::with_address(Delay, binding.route.address);
    let mut tries = 0u8;
    let mut restarted = false;
    let mut errors = 0u32;
    let mut last: Option<TagRead> = None;
    loop {
        let scan = SCAN.lock(|slot| {
            let scan = slot.get();
            if scan.enabled {
                slot.set(Scan {
                    pending: None,
                    ..scan
                });
            }
            scan
        });
        if !scan.enabled {
            READ_NOW.wait().await;
            continue;
        }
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
            scan.pending,
        )
        .await;
        if !same_scan(scan.generation) {
            READ_NOW.wait().await;
            continue;
        }
        let bus_failed = matches!(&result, Err(drv_clrc663::Error::Bus(_)));
        if bus_failed && !restarted {
            // A top-level bus error is from selection, before a page write.
            retain_unattempted(&scan);
            lose_read();
            restarted = true;
            pulse_reset(&mut reset).await;
            continue;
        }
        restarted = false;
        let incomplete = matches!(&result, Ok((tag, _)) if tag.use_s.is_none());
        let complete = result.is_ok() && !incomplete;
        match result {
            Ok((tag, status)) => {
                if incomplete
                    && status == WriteStatus::Unchanged
                    && scan.pending.is_some_and(|update| update.uid == tag.uid)
                {
                    retain_unattempted(&scan);
                }
                match status {
                    WriteStatus::Unchanged => {}
                    WriteStatus::Confirmed { stored, value } => {
                        defmt::info!("rfid: wrote use {} s to the tag (was {})", value, stored)
                    }
                    WriteStatus::Failed => defmt::warn!("rfid: writing the use to the tag failed"),
                }
                if last != Some(tag) {
                    defmt::info!("rfid: tag use={} pages={}", tag.use_s, tag.pages.is_some());
                }
                last = Some(tag);
                publish(tag);
                // An unreadable replacement still revokes the old account
                // association. Only a readable tag can seed a new one.
                TAG.signal(tag);
            }
            Err(e) => {
                lose_read();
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
        if complete {
            tries = 0;
            MISSING.reset();
            READ_NOW.wait().await;
        } else if incomplete || !scan.known {
            // Search until a tag becomes readable, including when a reader
            // recovers without a door edge. Never reset for a missing tag.
            tries = tries.saturating_add(1);
            let delay = if tries < 10 {
                100
            } else {
                MISSING.signal(());
                5000
            };
            if embassy_time::with_timeout(
                embassy_time::Duration::from_millis(delay),
                READ_NOW.wait(),
            )
            .await
            .is_ok()
            {
                tries = 0;
            }
        } else {
            // A known filter keeps its account after a failed periodic
            // scan. Let the next request initiate a read, with no background
            // resets while a previously working reader remains unresponsive.
            READ_NOW.wait().await;
        }
    }
}

/// Keep the request for the reader's existing recovery pass, unless a door
/// edge or a newer request has already superseded it.
fn retain_unattempted(scan: &Scan) {
    if scan.retrying || scan.pending.is_none() {
        return;
    }
    SCAN.lock(|slot| {
        let mut current = slot.get();
        if current.enabled && current.generation == scan.generation && current.pending.is_none() {
            current.pending = scan.pending;
            current.retrying = true;
            slot.set(current);
        }
    });
}

fn same_scan(generation: u32) -> bool {
    // The supervisor can see a brief opening while control is sending a
    // reply. Reject the old scan even before control advances the generation.
    // This check leaves the opening pending for control and cannot recall an
    // I2C transfer the reader has already submitted.
    SCAN.lock(|scan| scan.get().generation == generation && !crate::motor::contact_interrupted())
}

fn publish(tag: TagRead) {
    SCAN.lock(|scan| {
        scan.set(Scan {
            latest: Some(tag),
            known: tag.use_s.is_some(),
            ..scan.get()
        })
    });
}

fn lose_read() {
    SCAN.lock(|scan| {
        scan.set(Scan {
            latest: None,
            ..scan.get()
        })
    });
    TAG.reset();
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
        // The use page stores weighted seconds as a little-endian word.
        Ok(block) => rfid::use_seconds(&block),
        Err(_) => None,
    };
    (pages, use_s)
}
