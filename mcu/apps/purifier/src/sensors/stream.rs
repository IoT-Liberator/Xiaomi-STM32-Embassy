//! Receive particle data independently of display, radio and storage traffic.
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_time::{Instant, Timer};
// Timestamp bytes on reception so a busy EEPROM or climate bus cannot
// extend the freshness of a completed frame.
pub(crate) static PARTICLES: embassy_sync::channel::Channel<
    CriticalSectionRawMutex,
    (u64, u8),
    128,
> = embassy_sync::channel::Channel::new();

#[embassy_executor::task]
pub(crate) async fn particle_rx(mut rx: embassy_stm32::usart::BufferedUartRx<'static>) {
    use embedded_io_async::Read;
    let mut buffer = [0; 32];
    loop {
        match rx.read(&mut buffer).await {
            Ok(0) | Err(_) => Timer::after_millis(5).await,
            Ok(count) => {
                let at = Instant::now().as_millis();
                for &byte in &buffer[..count] {
                    PARTICLES.send((at, byte)).await;
                }
            }
        }
    }
}
