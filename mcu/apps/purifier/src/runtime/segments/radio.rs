//! Nonblocking reply transmission keeps the contact sampling loop running.
use crate::stm32f030::uart::{Uart, dma::Buffered};
use miot_session::{Link, Reports};
use purifier::{Appliance, SegmentPanel};

pub fn buffered(uart: Uart) -> Buffered {
    unsafe extern "C" {
        static mut _radio_rx: [u8; 32];
    }
    // SAFETY: segments.x reserves these 32 bytes after the vector table.
    // No other peripheral on the segment boards uses DMA.
    unsafe { Buffered::new(uart, core::ptr::addr_of_mut!(_radio_rx).cast()) }
}

/// The radio replies only after a complete line. Interleave each transmitted
/// byte with contact checks and sensor sampling, even if TXE stays low.
/// The peer waits for a complete line, so the session in `miot/mod.rs`
/// can reuse the consumed RX buffer until transmission finishes.
#[inline(never)]
pub fn service(
    radio: &mut Buffered,
    link: &mut Link,
    reports: &mut Reports<Appliance<SegmentPanel>>,
    now: u64,
    state: &mut Appliance<SegmentPanel>,
    inputs: &mut purifier::PolledInputs,
) {
    if link.transmitting(|byte| radio.try_send(byte)) {
        return;
    }
    let next = match radio.receive() {
        Ok(Some(byte)) => inputs.receive_radio(link, reports, byte, now, state),
        Ok(None) => reports.poll(link, now, state),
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
