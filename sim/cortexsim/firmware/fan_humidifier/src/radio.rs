//! The fan and humidifier probes transmit one complete reply per host exchange.
pub use crate::stm32f030::uart::Uart as Radio;
use core::convert::Infallible;
use smartmi_link::UartTx;

impl UartTx for Radio {
    type Error = Infallible;

    fn write_frame(&mut self, bytes: &[u8]) -> Result<(), Infallible> {
        for &byte in bytes {
            while !self.try_send(byte) {}
        }
        Ok(())
    }
}
