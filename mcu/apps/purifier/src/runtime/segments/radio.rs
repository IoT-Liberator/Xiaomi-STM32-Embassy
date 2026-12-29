//! Nonblocking reply transmission keeps the contact sampling loop running.
use crate::stm32f030::uart::Uart;
use miot_session::{Frame, Link, Reports};
use purifier::{Appliance, SegmentPanel};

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
        radio: &Uart,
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
            Some(byte) => inputs.receive_radio(link, reports, byte, now, state),
            None => reports.poll(link, now, state),
        };
        self.offset = 0;
    }

    fn sending(&mut self, radio: &Uart) -> bool {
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
