//! Display transport on the SPI peripheral and DMA channel assigned by the board.
//! The board binding derives the divider and select timing from the attached display.
use display_core::Interface;
use embassy_stm32::{
    self as hal,
    gpio::{Level, Output},
    spi,
};

/// An incomplete OLED transaction.
#[derive(Debug)]
pub enum TransferError {
    /// The SPI peripheral rejected the transfer.
    Spi(spi::Error),
    /// DMA did not complete in time.
    Timeout,
}

/// SPI TX with DMA, explicit D/C and active-low chip select.
pub struct Oled {
    pub(crate) reset: Output<'static>,
    pub(crate) spi: spi::Spi<'static, hal::mode::Async, spi::mode::Master>,
    pub(crate) cs: Output<'static>,
    pub(crate) dc: Output<'static>,
    pub(crate) registers: hal::pac::spi::Spi,
    pub(crate) setup_cycles: u32,
    pub(crate) hold_cycles: u32,
}

struct Selected<'a>(&'a mut Output<'static>, u32);
impl Drop for Selected<'_> {
    fn drop(&mut self) {
        cortex_m::asm::delay(self.1);
        self.0.set_high();
    }
}

impl Oled {
    async fn transfer(&mut self, level: Level, bytes: &[u8]) -> Result<(), TransferError> {
        self.dc.set_level(level);
        self.cs.set_low();
        cortex_m::asm::delay(self.setup_cycles);
        // Release CS even if the caller cancels an outstanding DMA transfer.
        let _selected = Selected(&mut self.cs, self.hold_cycles);
        // Bound a stalled DMA transfer independently of the selected SPI divider.
        // Leave room for the rest of the executor to run after the DMA interrupt.
        let result = embassy_time::with_timeout(
            embassy_time::Duration::from_millis(100),
            self.spi.write(bytes),
        )
        .await;
        match result {
            Ok(result) => result.map_err(TransferError::Spi),
            Err(_) => {
                // Cancellation stops DMA. SPI still has the DMA request enabled.
                self.registers.cr2().modify(|w| w.set_txdmaen(false));
                self.registers.cr1().modify(|w| w.set_spe(false));
                Err(TransferError::Timeout)
            }
        }
    }
}

impl Interface for Oled {
    type Error = TransferError;
    async fn command(&mut self, bytes: &[u8]) -> Result<(), Self::Error> {
        self.transfer(Level::Low, bytes).await
    }
    async fn data(&mut self, bytes: &[u8]) -> Result<(), Self::Error> {
        self.transfer(Level::High, bytes).await
    }
    async fn delay_ms(&mut self, ms: u32) {
        embassy_time::Timer::after_millis(u64::from(ms)).await;
    }
}
