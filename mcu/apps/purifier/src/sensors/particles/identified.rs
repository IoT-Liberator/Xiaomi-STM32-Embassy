//! Interrupt-driven PM sensor reception in thread mode.
//! The parser in `crates/drivers/pms/src/lib.rs` checks the frame. Only a
//! complete reading enters `PM_READING`. In `runtime/control.rs`, `run`
//! consumes the sample and `update_demand` publishes the resulting RPM.
//! `crates/purifier-runtime/src/fresh_readings.rs` uses `Fresh` from
//! `crates/purifier-core/src/air.rs` to expire a sample at PM_STALE_MS.
//! `crates/purifier-sensors/src/pm.rs` timestamps the completed frame.
//! `sim/cortexsim/tests/particles/frames.rs` exercises corruption and silence.
//! The shared checksum and resynchronisation test is in `sim/cortexsim/tests/particles.rs`.
use drv_pms::{
    Kind,
    cubic::{self, AnswerParser, Identity},
};
use embassy_stm32::{
    gpio::Output,
    usart::{BufferedUartRx, BufferedUartTx},
};
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, signal::Signal};
use embassy_time::{Duration, Timer, with_timeout};
use embedded_io_async::{Read, Write};
use link_service::Particles;
use purifier_sensors::pm::{CoarseIndex, Receiver};

/// A complete frame and the identity known for its sensor. The reception
/// timestamp is shared by PM2.5 and every secondary measurement.
#[derive(Clone, Copy)]
pub(crate) struct ParticleReading {
    pub sequence: u32,
    pub at_ms: u64,
    pub pm25: u16,
    pub coarse: Option<CoarseIndex>,
    pub display_pm10: Option<u16>,
    pub particles: Particles,
}

pub(crate) static PM_READING: Signal<CriticalSectionRawMutex, ParticleReading> = Signal::new();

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
    let mut identity = Identity::default();
    let mut sequence = 0u32;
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
                let kind = reading.kind();
                if sample.changed {
                    identity = Identity::default();
                    defmt::info!("pm: another sensor, header {=u8:#x}", kind.header());
                }
                let pm25 = report(&reading, identity.calibration);
                sequence = sequence.wrapping_add(1);
                let mut frame = ParticleReading {
                    sequence,
                    at_ms: sample.at_ms,
                    pm25,
                    coarse: CoarseIndex::from_frame(&reading),
                    display_pm10: reading.physical_pm10(),
                    particles: Particles {
                        pm1: reading.pm1(),
                        pm10: reading.pm10(),
                        fan: reading.fan_speed(),
                        serial: identity.serial.filter(|_| kind == Kind::H43),
                        kind: Some(kind.header()),
                    },
                };
                PM_READING.signal(frame);
                if sample.first {
                    defmt::info!(
                        "pm: first reading {} (raw {}, header {=u8:#x}, version {=u8:#x})",
                        pm25,
                        reading.pm25(),
                        kind.header(),
                        reading.version()
                    );
                }
                if sample.identify {
                    identity = identify(&mut rx, &mut tx, &mut set).await;
                    // Report the serial even if the stream fails to resume.
                    // Keep the frame's sequence and acquisition time unchanged.
                    frame.particles.serial = identity.serial;
                    PM_READING.signal(frame);
                    defmt::info!(
                        "pm: sensor {=[u8]:a}, serial {}, calibration {}",
                        identity.version.as_ref().map_or(&[][..], |v| v.as_bytes()),
                        identity.serial.as_ref().map_or(&[][..], |s| &s[..]),
                        identity.calibration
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
