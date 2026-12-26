//! Independent MIIO peer and XMODEM sender. Faults affect one selected block.
use super::image::OFFER;
pub const ACK: u8 = 6;
pub const NAK: u8 = 21;
pub const CAN: u8 = 24;
pub const CRC_REQ: u8 = b'C';
const EOT: u8 = 4;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    Corrupt,
    Complement,
    Duplicate,
    Repeat,
    Skip,
    Cancel,
    Stall,
}
#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Phase {
    #[default]
    Poll,
    Start,
    Data,
    End,
    Silent,
    Cancelled,
}
#[derive(Default, Clone)]
pub struct Host {
    pub reply: Option<Vec<u8>>,
    pub image: Vec<u8>,
    pub block: usize,
    pub checksum: bool,
    pub no_eot: bool,
    pub fault: Option<(usize, Fault)>,
    pub then: Option<Box<Host>>,
    phase: Phase,
    line: Vec<u8>,
    index: usize,
    repeat: bool,
    pub lines: Vec<Vec<u8>>,
    pub log: Vec<u8>,
    pub sent: usize,
    pub resent: usize,
    pub repeats: usize,
    pub done: bool,
    pub crc: bool,
    pub polls: Vec<u64>,
    pub wire: Vec<(u64, u8)>,
}
impl Host {
    pub fn silent() -> Self {
        Self {
            block: 128,
            ..Default::default()
        }
    }
    pub fn reply(bytes: &[u8]) -> Self {
        Self {
            reply: Some(bytes.to_vec()),
            ..Self::silent()
        }
    }
    pub fn offer(image: Vec<u8>) -> Self {
        Self {
            image,
            ..Self::reply(OFFER)
        }
    }
    pub fn with(mut self, fault: Fault) -> Self {
        self.fault = Some((5, fault));
        self
    }
    pub fn count(&self, b: u8) -> usize {
        self.log.iter().filter(|&&v| v == b).count()
    }
    pub fn cancelled(&self) -> bool {
        self.phase == Phase::Cancelled
    }
    pub fn on_byte(&mut self, ms: u64, byte: u8, rx: &mut Vec<u8>) {
        self.wire.push((ms, byte));
        if matches!(self.phase, Phase::Silent | Phase::Cancelled) {
            if let Some(next) = self.then.as_mut() {
                return next.on_byte(ms, byte, rx);
            }
        }
        if self.phase == Phase::Poll {
            if byte != b'\r' {
                self.line.push(byte);
                return;
            }
            let line = std::mem::take(&mut self.line);
            if line == b"get_down" {
                self.polls.push(ms);
                if let Some(data) = &self.reply {
                    rx.extend(data)
                }
            } else if line.starts_with(b"result")
                && self
                    .reply
                    .as_ref()
                    .is_some_and(|s| s.windows(9).any(|w| w == b"update_fw"))
            {
                self.phase = Phase::Start;
            }
            self.lines.push(line);
            return;
        }
        self.log.push(byte);
        match (self.phase, byte) {
            (Phase::Start, CRC_REQ) if self.checksum => {}
            (Phase::Start, CRC_REQ | NAK) => {
                self.crc = byte == CRC_REQ;
                self.phase = Phase::Data;
                self.send(rx)
            }
            (Phase::Data, ACK) => {
                if !self.repeat {
                    self.index += 1
                }
                self.repeat = false;
                self.send(rx)
            }
            (Phase::Data, NAK) => {
                self.resent += 1;
                self.send(rx)
            }
            (Phase::Data, CAN) => self.phase = Phase::Cancelled,
            (Phase::End, ACK) => {
                self.done = true;
                self.phase = Phase::Poll;
            }
            (Phase::End, NAK) => rx.push(EOT),
            _ => {}
        }
    }
    fn send(&mut self, rx: &mut Vec<u8>) {
        let start = self.index * self.block;
        if start >= self.image.len() {
            self.phase = if self.no_eot {
                Phase::Silent
            } else {
                rx.push(EOT);
                Phase::End
            };
            return;
        }
        let fault = self.fault.filter(|(n, _)| *n == self.index).map(|(_, f)| f);
        if fault.is_some() && fault != Some(Fault::Repeat) {
            self.fault = None
        }
        match fault {
            Some(Fault::Stall) => {
                self.phase = Phase::Silent;
                return;
            }
            Some(Fault::Cancel) => {
                rx.extend([CAN, CAN]);
                self.phase = Phase::Silent;
                return;
            }
            Some(Fault::Skip) => {
                self.index += 1;
                return self.send(rx);
            }
            Some(Fault::Repeat) => {
                self.repeats += 1;
                self.repeat = true
            }
            Some(Fault::Duplicate) => self.repeat = true,
            _ => {}
        }
        let seq = (self.index + 1) as u8;
        rx.extend([
            if self.block == 128 { 1 } else { 2 },
            seq,
            !seq ^ u8::from(fault == Some(Fault::Complement)),
        ]);
        let offset = rx.len();
        rx.extend(&self.image[start..(start + self.block).min(self.image.len())]);
        rx.resize(offset + self.block, 0x1a);
        let payload = &rx[offset..];
        if self.crc {
            let mut crc = 0u16;
            for &b in payload {
                crc ^= u16::from(b) << 8;
                for _ in 0..8 {
                    crc = if crc & 0x8000 != 0 {
                        (crc << 1) ^ 0x1021
                    } else {
                        crc << 1
                    }
                }
            }
            rx.extend(crc.to_be_bytes());
        } else {
            rx.push(payload.iter().fold(0u8, |a, b| a.wrapping_add(*b)))
        }
        if fault == Some(Fault::Corrupt) {
            *rx.last_mut().unwrap() ^= 0x55
        }
        self.sent += 1;
    }
}
