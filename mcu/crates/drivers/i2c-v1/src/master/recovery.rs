//! Free a blocked bus: clocks by hand until the device lets SDA go, a STOP, and the controller
//! from its reset. The transfers in the file above call it.

use super::{Master, PE, SWRST};
use crate::{Port, Reg};

/// Half a clock by hand, 100 kHz.
const HALF_US: u64 = 5;
/// A device in the middle of a byte lets go after nine clocks at the latest.
const CLOCKS: u8 = 9;

impl<P: Port> Master<P> {
    fn pause(&mut self, us: u64) {
        let from = self.port.now_us();
        while self.port.now_us().saturating_sub(from) < us {}
    }

    /// Free the bus and set the controller up again.
    pub(super) fn recover(&mut self) {
        self.port.write(Reg::Cr1, 0);
        self.port.by_hand(true);
        self.pause(HALF_US);
        for _ in 0..CLOCKS {
            if self.port.sda_high() {
                break;
            }
            self.port.scl(false);
            self.pause(HALF_US);
            self.port.scl(true);
            self.pause(HALF_US);
        }
        // START, one bit and STOP: every device is at the beginning again. Both lines move
        // each time. The input filter of the F1 can keep a low level of either line that is
        // long gone, and only an edge on that line ends it, no reset (ES0340).
        self.port.sda(false);
        self.pause(HALF_US);
        self.port.scl(false);
        self.pause(HALF_US);
        self.port.scl(true);
        self.pause(HALF_US);
        self.port.sda(true);
        self.pause(HALF_US);
        self.port.by_hand(false);
        self.port.write(Reg::Cr1, SWRST);
        self.port.write(Reg::Cr1, 0);
        let [freq, ccr, trise] = self.timing;
        self.port.write(Reg::Cr2, freq);
        self.port.write(Reg::Ccr, ccr);
        self.port.write(Reg::Trise, trise);
        self.port.write(Reg::Cr1, PE);
    }
}
