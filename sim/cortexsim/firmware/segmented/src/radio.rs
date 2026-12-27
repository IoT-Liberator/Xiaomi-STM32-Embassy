//! Nonblocking reply transmission keeps the contact sampling loop running.
pub use crate::stm32f030::uart::Uart as Radio;
use miot_session::Frame;

/// The radio replies only after a complete line. Interleave each transmitted
/// byte with contact checks and sensor sampling, even if TXE stays low.
#[derive(Default)]
pub struct Reply {
    pending: Option<Frame>,
    offset: usize,
}

impl Reply {
    pub fn enqueue(&mut self, frame: Option<Frame>) {
        self.pending = frame;
        self.offset = 0;
    }

    pub fn sending(&mut self, radio: &Radio) -> bool {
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
