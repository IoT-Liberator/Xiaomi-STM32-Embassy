//! Receive particle data independently of display, radio and storage traffic.
//!
//! The pinned Embassy buffered driver logs and clears UART interrupt errors
//! without returning them from `read`. Only errors reported by `read` can
//! mark a discontinuity here. An unreported loss still relies on validation
//! and resynchronisation in the frame parser.
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::channel::Channel;
use embassy_time::{Instant, Timer};

pub(crate) enum ParticleInput {
    Byte { at_ms: u64, byte: u8 },
    UartError,
}

// A single queue preserves the position of an error relative to frame bytes.
pub(crate) static PARTICLES: Channel<CriticalSectionRawMutex, ParticleInput, 128> = Channel::new();

#[embassy_executor::task]
pub(crate) async fn particle_rx(mut rx: embassy_stm32::usart::BufferedUartRx<'static>) {
    use embedded_io_async::Read;
    let mut buffer = [0; 32];
    loop {
        match rx.read(&mut buffer).await {
            Ok(0) => Timer::after_millis(5).await,
            Ok(count) => {
                // Stamp the batch before queuing it. Time spent waiting for
                // control to consume the bytes must not renew the reading.
                let at_ms = Instant::now().as_millis();
                for &byte in &buffer[..count] {
                    PARTICLES.send(ParticleInput::Byte { at_ms, byte }).await;
                }
            }
            Err(_) => {
                let retry = Timer::after_millis(5);
                PARTICLES.send(ParticleInput::UartError).await;
                retry.await;
            }
        }
    }
}
