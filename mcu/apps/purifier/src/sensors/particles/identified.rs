//! Interrupt-driven PM sensor reception in thread mode.
//! The parser in `crates/drivers/pms/src/lib.rs` checks the frame. Only a
//! complete reading enters `PM_READING`. In `runtime/control.rs`, `run`
//! consumes the sample and `update_demand` publishes the resulting RPM.
//! `crates/purifier-runtime/src/fresh_readings.rs` uses `Fresh` from
//! `crates/purifier-core/src/air.rs` to expire a sample at PM_STALE_MS.
//! `crates/purifier-sensors/src/pm.rs` timestamps the completed frame.
//! `sim/cortexsim/tests/particles/frames.rs` exercises corruption and silence.
//! The shared checksum and resynchronisation test is in `sim/cortexsim/tests/particles.rs`.
use core::cell::Cell;
use drv_pms::{
    Kind,
    cubic::{self, AnswerParser, Identity},
};
use embassy_stm32::{
    gpio::Output,
    usart::{BufferedUartRx, BufferedUartTx},
};
use embassy_sync::{
    blocking_mutex::{Mutex, raw::CriticalSectionRawMutex},
    signal::Signal,
};
use embassy_time::{Duration, Timer, with_timeout};
use embedded_io_async::{Read, Write};
use purifier_sensors::pm::Receiver;

/// Latest valid reading: (reception time in ms since boot, PM2.5 in µg/m³ as reported, see
/// `report`). The time is taken when the frame completes, so a late consumer cannot make an old
/// reading look fresh.
pub static PM_READING: Signal<CriticalSectionRawMutex, (u64, u16)> = Signal::new();

/// Identity of a header-0x43 sensor, read when its first frames arrive and kept until another
/// kind of sensor replaces it; `None` until then and for other kinds. Its serial number is MIIO 91:13.
pub static PM_IDENTITY: Mutex<CriticalSectionRawMutex, Cell<Option<Identity>>> =
    Mutex::new(Cell::new(None));

/// PM1.0, PM10 and the sensor's own fan speed from the latest frame (MIIO 91:10–91:12); each
/// `None` where this kind of sensor does not send it.
pub static BESIDE_PM25: Mutex<CriticalSectionRawMutex, Cell<BesidePm25>> =
    Mutex::new(Cell::new(BesidePm25 {
        pm1: None,
        pm10: None,
        display_pm10: None,
        fan: None,
    }));

/// Header byte of the sensor in use, once a frame came (MIIO 91:14).
static PM_KIND: Mutex<CriticalSectionRawMutex, Cell<Option<u8>>> = Mutex::new(Cell::new(None));

/// What a frame carries beside PM2.5.
#[derive(Clone, Copy)]
pub struct BesidePm25 {
    pm1: Option<u16>,
    pm10: Option<u16>,
    display_pm10: Option<u16>,
    /// Speed of the sensor's own fan.
    fan: Option<u16>,
}

/// What the sensor reports beyond PM2.5, for a fresh reading.
pub fn particles() -> link_service::Particles {
    let BesidePm25 { pm1, pm10, fan, .. } = BESIDE_PM25.lock(Cell::get);
    link_service::Particles {
        pm1,
        pm10,
        fan,
        serial: PM_IDENTITY.lock(Cell::get).and_then(|id| id.serial),
        kind: PM_KIND.lock(Cell::get),
    }
}

/// A physically qualified PM10 observation from the latest frame.
/// The consumer checks freshness with the same frame's PM2.5.
pub fn display_pm10() -> Option<u16> {
    BESIDE_PM25.lock(Cell::get).display_pm10
}

/// How long to wait for each identity answer.
const ANSWER_TIMEOUT: Duration = Duration::from_millis(500);
/// How long SET is held low to bring the sensor back to its frame stream.
const SET_PULSE: Duration = Duration::from_secs(1);

/// The value reported for a reading: converted as the original does for an H42 sensor, and with
/// the sensor's own calibration coefficient divided out for an H43 (`docs/DRIVER_PMS.md`).
fn report(reading: &drv_pms::Reading, calibration: Option<u8>) -> u16 {
    match (reading.kind(), calibration) {
        (Kind::H43, Some(c)) => cubic::uncalibrate(reading.reported_pm25(), c),
        _ => reading.reported_pm25(),
    }
}

/// Ask a header-0x43 sensor for its version, serial number and calibration, then pulse SET low so
/// that it streams frames again: its first request stops the stream (PM2008M_UART.md).
async fn identify(
    rx: &mut BufferedUartRx<'static>,
    tx: &mut BufferedUartTx<'static>,
    set: &mut Output<'static>,
) -> Identity {
    let mut identity = Identity::default();
    let mut parser = AnswerParser::new();
    let mut buf = [0u8; 32];
    for (request, cmd) in [
        (cubic::REQ_VERSION, cubic::CMD_VERSION),
        (cubic::REQ_SERIAL, cubic::CMD_SERIAL),
        (cubic::REQ_CALIBRATION, cubic::CMD_CALIBRATION),
    ] {
        if tx.write_all(&request).await.is_err() {
            defmt::warn!("pm: identity request failed");
            continue;
        }
        let answered = with_timeout(ANSWER_TIMEOUT, async {
            loop {
                match rx.read(&mut buf).await {
                    Ok(n) => {
                        for &b in buf.get(..n).unwrap_or(&[]) {
                            if let Some(answer) = parser.push(b) {
                                identity.take(&answer);
                                if answer.cmd == cmd {
                                    return;
                                }
                            }
                        }
                    }
                    Err(_) => parser.reset(),
                }
            }
        })
        .await;
        if answered.is_err() {
            defmt::warn!("pm: no answer to identity request {=u8:#x}", cmd);
        }
    }
    set.set_low();
    Timer::after(SET_PULSE).await;
    set.set_high();
    identity
}

#[embassy_executor::task]
pub async fn pm_task(
    mut rx: BufferedUartRx<'static>,
    mut tx: BufferedUartTx<'static>,
    mut set: Output<'static>,
) {
    let mut receiver = Receiver::new();
    let mut errors = 0u32;
    let mut calibration = None;
    loop {
        match receiver
            .receive(&mut rx, || embassy_time::Instant::now().as_millis())
            .await
        {
            Ok(Some(sample)) => {
                purifier_boards::retained_state::note_step(
                    purifier_boards::retained_state::step::INPUT,
                );
                let reading = sample.raw;
                if sample.first || sample.changed {
                    PM_KIND.lock(|c| c.set(Some(reading.kind().header())));
                }
                if sample.changed {
                    calibration = None;
                    PM_IDENTITY.lock(|c| c.set(None));
                    defmt::info!(
                        "pm: another sensor, header {=u8:#x}",
                        reading.kind().header()
                    );
                }
                let pm25 = report(&reading, calibration);
                BESIDE_PM25.lock(|c| {
                    c.set(BesidePm25 {
                        pm1: reading.pm1(),
                        pm10: reading.pm10(),
                        display_pm10: reading.physical_pm10(),
                        fan: reading.fan_speed(),
                    })
                });
                PM_READING.signal((sample.at_ms, pm25));
                if sample.first {
                    defmt::info!(
                        "pm: first reading {} (raw {}, header {=u8:#x}, version {=u8:#x})",
                        pm25,
                        reading.pm25(),
                        reading.kind().header(),
                        reading.version()
                    );
                }
                if sample.identify {
                    let id = identify(&mut rx, &mut tx, &mut set).await;
                    calibration = id.calibration;
                    PM_IDENTITY.lock(|c| c.set(Some(id)));
                    defmt::info!(
                        "pm: sensor {=[u8]:a}, serial {}, calibration {}",
                        id.version.as_ref().map_or(&[][..], |v| v.as_bytes()),
                        id.serial.as_ref().map_or(&[][..], |s| &s[..]),
                        calibration
                    );
                }
            }
            Ok(None) => {}
            Err(_) => {
                errors = errors.saturating_add(1);
                if errors.is_power_of_two() {
                    defmt::warn!("pm UART read errors: {}", errors);
                }
                Timer::after(Duration::from_millis(10)).await;
            }
        }
    }
}
