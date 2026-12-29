//! Nonblocking reply transmission keeps the contact sampling loop running.
use crate::stm32f030::uart::{Uart, dma::Buffered};
use miot_session::{Frame, Link, Reports};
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
#[derive(Default)]
pub struct Reply {
    pending: Option<Frame>,
    offset: usize,
}

impl Reply {
    /// Keep transient frame buffers out of the polling loop's stack frame.
    #[inline(never)]
    pub fn service(
        &mut self,
        radio: &mut Buffered,
        link: &mut Link,
        reports: &mut Reports<Appliance<SegmentPanel>>,
        now: u64,
        state: &mut Appliance<SegmentPanel>,
        inputs: &mut purifier::PolledInputs,
    ) {
        if self.sending(radio) {
            return;
        }
        self.pending = match radio.receive() {
            Ok(Some(byte)) => inputs.receive_radio(link, reports, byte, now, state),
            Ok(None) => reports.poll(link, now, state),
            Err(_) => {
                link.receive_error();
                None
            }
        };
        self.offset = 0;
    }

    fn sending(&mut self, radio: &Buffered) -> bool {
        let Some(frame) = &self.pending else {
            return false;
        };
        let bytes = frame.as_bytes();
        if radio.try_send(bytes[self.offset]) {
            self.offset += 1;
            if self.offset == bytes.len() {
                self.pending = None;
            }
        }
        true
    }
}
