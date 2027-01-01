//! Nonblocking reply transmission keeps the contact sampling loop running.
use crate::stm32f030::uart::{Uart, dma::Buffered};

use miot_session::{Link, Reports};
use purifier::{Appliance, Numeric};

const RX: u32 = purifier_profiles::transport::DMA_RADIO.rx as u32;
pub type RadioPort = Buffered<{ super::BOARD.resources.radio_dma_channel }, RX>;

pub fn buffered(uart: Uart) -> RadioPort {
    unsafe extern "C" {
        static mut _radio_rx: [u8; RX as usize];
    }
    // SAFETY: segments.x reserves the DMA ring after the vector table.
    // No other peripheral on the segment boards uses DMA.
    unsafe { Buffered::new(uart, core::ptr::addr_of_mut!(_radio_rx).cast()) }
}

/// The radio replies only after a complete line. Interleave each transmitted
/// byte with contact checks and sensor sampling, even if TXE stays low.
/// The peer waits for a complete line, so `miot_session::Link` can reuse
/// the consumed RX buffer until transmission finishes.
#[inline(never)]
pub fn service(
    radio: &mut RadioPort,
    link: &mut Link,
    reports: &mut Reports<Appliance<Numeric>>,
    now: u64,
    state: &mut Appliance<Numeric>,
    inputs: &mut purifier::Polling,
) {
    if link.transmitting(|byte| radio.try_send(byte)) {
        return;
    }
    let next = match radio.receive() {
        Ok(byte) => inputs.service_radio(link, reports, byte, now, state),
        Err(_) => {
            link.receive_error();
            None
        }
    };
    // Borrow the reply in place. Moving the frame can allocate a second
    // 520-byte slot that overlaps the retained motor latch on 8 KiB boards.
    if let Some(ref frame) = next {
        link.queue_reply(frame);
    }
}
