//! Single full-duplex particle UART owner on the five OLED boards.
//!
//! Stamp the batch containing a frame's final byte before queueing it.
//! runtime/control.rs drains events in order. Appliance::particle_batch in air_control.rs
//! feeds particle-diagnostics::Monitor before drv_pms::Driver validates the
//! frame and runs Cubic identification (crates/drivers/pms/src/driver.rs).
//! The polled adapter in polling/particles.rs uses that same driver directly.
//! Both feed Cycle::step in mcu/crates/purifier-runtime/src/cycle.rs.
//! Follow motor/interrupt.rs from the curve decision through to the timer.
//! PM_STALE_MS in crates/purifier-core/src/freshness.rs applies from the
//! original acquisition (5 s), even while the radio retains a value during sleep.
//! In Appliance::control, outputs/particles.rs gates the silence fault during
//! the first 14 s awake. Retained values bypass the measurement tracker in
//! crates/purifier-runtime/src/fresh_readings.rs. The hold adds no time to it.
//! boards/purifier-boards/src/lib.rs provides particle_recovery_ms independently
//! of the power schedule. sim/cortexsim/tests/particles.rs registers the
//! scenarios in particles/dialogue.rs and particles/frames.rs.
//!
//! Embassy 0.6 handles IRQ errors internally. Only errors delivered by the
//! read API or a known queue loss can explicitly break an incomplete frame.
use embassy_futures::select::{Either, select};
use embassy_stm32::usart::{BufferedUartRx, BufferedUartTx};
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, channel::Channel};
use embassy_time::{Duration, Instant, Timer, with_timeout};
use embedded_io_async::{Read, Write};
use particle_diagnostics::Packet;
use purifier::Appliance;

const PORT: purifier_profiles::transport::Transport = crate::runtime::PORTS.particles;
// Give other tasks time to progress after empty and failed reads.
const READ_BACKOFF_MS: u64 = 5;

enum Event {
    Data([u8; PORT.read_chunk], usize),
    Error,
    Completed(bool),
}
static EVENTS: Channel<CriticalSectionRawMutex, (u64, Event), { PORT.receive_slots }> =
    Channel::new();
static TX: Channel<CriticalSectionRawMutex, Packet, { PORT.send_slots }> = Channel::new();

pub async fn ready() {
    EVENTS.ready_to_receive().await
}

pub fn drain(app: &mut Appliance) {
    while let Ok((at, event)) = EVENTS.try_receive() {
        match event {
            Event::Data(bytes, n) => app.particle_batch(at, &bytes[..n]),
            Event::Error => app.particle_gap(at, 0),
            Event::Completed(ok) => app.particle_transmitted(at, ok),
        }
    }
}

pub fn send(app: &mut Appliance, now: u64, packet: Option<Packet>) {
    if let Some(packet) = packet
        && TX.try_send(packet).is_err()
    {
        app.particle_transmitted(now, false);
    }
}

#[embassy_executor::task]
pub async fn uart(mut rx: BufferedUartRx<'static>, mut tx: BufferedUartTx<'static>) {
    let mut buffer = [0; PORT.read_chunk];
    loop {
        let event = match select(TX.receive(), rx.read(&mut buffer)).await {
            Either::First(packet) => {
                // 41 bytes at 9600 8N1 take at most 43 ms. During this
                // write the peripheral continues receiving into its 128-byte ring.
                let sent = with_timeout(Duration::from_millis(drv_pms::WRITE_MS), async {
                    tx.write_all(packet.bytes()).await?;
                    tx.flush().await
                })
                .await;
                Event::Completed(matches!(sent, Ok(Ok(()))))
            }
            Either::Second(Ok(0)) => {
                Timer::after_millis(READ_BACKOFF_MS).await;
                continue;
            }
            Either::Second(Ok(n)) => Event::Data(buffer, n),
            Either::Second(Err(_)) => Event::Error,
        };
        let retry = matches!(event, Event::Error);
        EVENTS.send((Instant::now().as_millis(), event)).await;
        if retry {
            Timer::after_millis(READ_BACKOFF_MS).await;
        }
    }
}
