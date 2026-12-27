//! Ideal PB10/PB11 climate peer for the CA4 reference simulation.
//! SCL and SDA have pull-ups. Only a selected 0x44 device can pull SDA low.
//! A single-shot conversion is immediately ready. The peer also accepts
//! the fetch command before readout. No EEPROM or other sensors respond.

use cortexsim_core::{f4::signals::HwEvent, system::System};

const PORT_B: u8 = 1;
const SCL: u8 = 10;
const SDA: u8 = 11;
const ADDRESS: u8 = 0x44;
// Synthetic SHT3x 25 °C and 50 %RH with independent CRCs.
#[cfg(test)]
const SAMPLE: [u8; 6] = [0x66, 0x66, 0x93, 0x80, 0x00, 0xa2];

#[derive(Default, Clone, Copy)]
enum Phase {
    #[default]
    Idle,
    Address,
    Command,
    Argument(u8),
    Read(usize),
    AwaitStop,
}

#[derive(Default)]
pub(super) struct Peer {
    frame: [u8; 6],
    cursor: usize,
    scl: bool,
    phase: Phase,
    clocks: u8,
    byte: u8,
    ready: bool,
    complete: bool,
}

impl Peer {
    pub(super) fn new(sys: &System, frame: [u8; 6]) -> Self {
        let hub = &sys.p.f4;
        // An observer outside the peripheral map yields control at GPIO
        // changes, before the next instruction can sample the bus.
        let pin = HwEvent::Pin {
            port: PORT_B,
            pin: SCL,
            level: true,
        };
        hub.sig.listen(0xffff_0000, pin.bit());
        for line in [SCL, SDA] {
            hub.drive_pin(sys, PORT_B, line, Some(true));
        }
        Self {
            frame,
            cursor: hub.pin_events.borrow().len(),
            scl: true,
            ..Self::default()
        }
    }

    pub(super) fn complete(&self) -> bool {
        self.complete
    }

    pub(super) fn service(&mut self, sys: &System) {
        let hub = &sys.p.f4;
        let events = hub.pin_events.borrow();
        for edge in &events[self.cursor..] {
            if edge.port != PORT_B {
                continue;
            }
            match edge.pin {
                SDA if self.scl => self.boundary(edge.level),
                SCL if self.scl != edge.level => {
                    self.scl = edge.level;
                    if self.scl {
                        self.rise(hub.level(PORT_B, SDA));
                    } else {
                        hub.drive_pin(sys, PORT_B, SDA, Some(self.fall()));
                    }
                }
                _ => {}
            }
        }
        self.cursor = events.len();
    }

    // SDA falling while SCL is high starts or restarts a transaction.
    fn boundary(&mut self, stop: bool) {
        self.complete |= stop && matches!(self.phase, Phase::AwaitStop);
        self.phase = if stop { Phase::Idle } else { Phase::Address };
        self.clocks = 0;
        self.byte = 0;
    }

    fn rise(&mut self, high: bool) {
        if matches!(self.phase, Phase::Idle | Phase::AwaitStop) {
            return;
        }
        self.clocks += 1;
        if self.clocks <= 8 {
            self.byte = (self.byte << 1) | u8::from(high);
        } else {
            self.phase = self.after_ack(high);
            self.clocks = 0;
            self.byte = 0;
        }
    }

    // The receiver owns the ninth clock. Verify the byte actually seen
    // on SDA, including the controller's ACKs and final NACK.
    fn after_ack(&mut self, high: bool) -> Phase {
        if let Phase::Read(index) = self.phase {
            return match (
                self.byte == self.frame[index],
                high,
                index + 1 == self.frame.len(),
            ) {
                (true, false, false) => Phase::Read(index + 1),
                (true, true, true) => Phase::AwaitStop,
                _ => Phase::Idle,
            };
        }
        if high {
            return Phase::Idle;
        }
        let Some(next) = self.accept() else {
            return Phase::Idle;
        };
        if matches!(self.phase, Phase::Argument(0x2c)) {
            self.ready = true;
        } else if matches!(next, Phase::Read(0)) {
            self.ready = false;
        }
        next
    }

    // Only change SDA while the clock is low.
    fn fall(&self) -> bool {
        match self.phase {
            Phase::Read(index) if self.clocks < 8 => self.frame[index] & (0x80 >> self.clocks) != 0,
            _ if self.clocks == 8 => self.accept().is_none(),
            _ => true,
        }
    }

    fn accept(&self) -> Option<Phase> {
        match (self.phase, self.byte) {
            (Phase::Address, byte) if byte == ADDRESS << 1 => Some(Phase::Command),
            (Phase::Address, byte) if byte == (ADDRESS << 1 | 1) && self.ready => {
                Some(Phase::Read(0))
            }
            (Phase::Command, 0x2c) => Some(Phase::Argument(0x2c)),
            (Phase::Command, 0xe0) if self.ready => Some(Phase::Argument(0xe0)),
            (Phase::Argument(0x2c), 0x06) => Some(Phase::Idle),
            (Phase::Argument(0xe0), 0) if self.ready => Some(Phase::Idle),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn send(peer: &mut Peer, byte: u8) -> bool {
        for bit in (0..8).rev() {
            peer.rise(byte & (1 << bit) != 0);
        }
        let nack = peer.fall();
        peer.rise(nack);
        !nack
    }

    fn receive(peer: &mut Peer, last: bool) -> u8 {
        let mut byte = 0;
        for _ in 0..8 {
            let bit = peer.fall();
            byte = (byte << 1) | u8::from(bit);
            peer.rise(bit);
        }
        assert!(peer.fall(), "peer must release SDA on the ninth clock");
        peer.rise(last);
        byte
    }

    fn measure(peer: &mut Peer) {
        peer.boundary(false);
        for byte in [0x88, 0x2c, 0x06] {
            assert!(send(peer, byte));
        }
        peer.boundary(true);
    }

    #[test]
    fn only_a_selected_sensor_with_a_conversion_returns_data() {
        let mut peer = Peer {
            frame: SAMPLE,
            ..Peer::default()
        };
        for address in [0x80, 0xa0, 0x89] {
            peer.boundary(false);
            assert!(!send(&mut peer, address));
        }
        peer.boundary(false);
        assert!(send(&mut peer, 0x88));
        assert!(send(&mut peer, 0x2c));
        assert!(!send(&mut peer, 0xff));
        peer.boundary(false);
        assert!(!send(&mut peer, 0x89));
        assert!(!peer.complete());
    }

    #[test]
    fn early_nack_discards_the_sample_and_next_conversion_recovers() {
        let mut peer = Peer {
            frame: SAMPLE,
            ..Peer::default()
        };
        measure(&mut peer);
        peer.boundary(false);
        assert!(send(&mut peer, 0x89));
        receive(&mut peer, true);
        peer.boundary(true);
        assert!(!peer.complete());

        measure(&mut peer);
        peer.boundary(false);
        for byte in [0x88, 0xe0, 0x00] {
            assert!(send(&mut peer, byte));
        }
        peer.boundary(false); // repeated START
        assert!(send(&mut peer, 0x89));
        for (index, expected) in SAMPLE.into_iter().enumerate() {
            assert_eq!(receive(&mut peer, index + 1 == SAMPLE.len()), expected);
        }
        assert!(!peer.complete());
        peer.boundary(true);
        assert!(peer.complete());
    }
}
