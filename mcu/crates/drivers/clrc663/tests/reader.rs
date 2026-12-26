//! Host tests: CRC_A, frames, and the select/read/auth flows against a register-level fake.
use drv_clrc663::*;
use embassy_futures::block_on;
use embedded_hal_async::i2c::{ErrorType, I2c, Operation};
use proptest::prelude::*;

#[test]
fn crc_a_matches_known_frames() {
    // READ page 0 and HLTA, as printed in the NTAG and ISO/IEC 14443-3 documents.
    assert_eq!(crc_a(&[0x30, 0x00]), [0x02, 0xA8]);
    assert_eq!(crc_a(&[0x50, 0x00]), [0x57, 0xCD]);
}

#[test]
fn select_frame_carries_its_crc() {
    let part = [0x88, 0x04, 0x13, 0xA1, 0x88 ^ 0x04 ^ 0x13 ^ 0xA1];
    assert!(bcc_ok(&part));
    let f = select_frame(0x93, &part);
    assert_eq!(f[..7], [0x93, 0x70, 0x88, 0x04, 0x13, 0xA1, part[4]]);
    assert_eq!(crc_a(&f[..7]), [f[7], f[8]]);
}

proptest! {
    #[test]
    fn the_crc_over_a_frame_and_its_crc_is_zero(data in proptest::collection::vec(any::<u8>(), 0..32)) {
        // Appending the CRC makes the CRC over the whole frame the fixed residue of CRC_A.
        let crc = crc_a(&data);
        let mut all = data.clone();
        all.extend_from_slice(&crc);
        prop_assert_eq!(crc_a(&all), [0x00, 0x00]);
    }
}

/// A seven-byte-UID NTAG behind a register-level reader fake.
struct Fake {
    regs: [u8; 256],
    pointer: u8,
    fifo_in: Vec<u8>,
    fifo_out: Vec<u8>,
    uid: [u8; 7],
    pwd: [u8; 4],
    authed: bool,
    pages: [[u8; 4]; 45],
    present: bool,
    log: Vec<Vec<u8>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Nack;
impl embedded_hal_async::i2c::Error for Nack {
    fn kind(&self) -> embedded_hal_async::i2c::ErrorKind {
        embedded_hal_async::i2c::ErrorKind::NoAcknowledge(
            embedded_hal_async::i2c::NoAcknowledgeSource::Address,
        )
    }
}

impl Fake {
    fn new() -> Self {
        let uid = [0x04, 0x13, 0xA1, 0x52, 0x74, 0x19, 0x90];
        let mut pages = [[0u8; 4]; 45];
        pages[0] = [uid[0], uid[1], uid[2], 0x88 ^ uid[0] ^ uid[1] ^ uid[2]];
        pages[1] = [uid[3], uid[4], uid[5], uid[6]];
        pages[8] = 1234u32.to_le_bytes();
        let mut regs = [0u8; 256];
        regs[usize::from(reg::VERSION)] = 0x18;
        Self {
            regs,
            pointer: 0,
            fifo_in: Vec::new(),
            fifo_out: Vec::new(),
            uid,
            pwd: [1, 2, 3, 4],
            authed: false,
            pages,
            present: true,
            log: Vec::new(),
        }
    }

    fn with_crc(mut v: Vec<u8>) -> Vec<u8> {
        let crc = crc_a(&v);
        v.extend_from_slice(&crc);
        v
    }

    fn answer(&mut self, tx: &[u8]) -> Option<Vec<u8>> {
        if !self.present {
            return None;
        }
        let u = self.uid;
        let bcc = |a: &[u8]| a.iter().fold(0, |x, y| x ^ y);
        let cl1 = [0x88, u[0], u[1], u[2]];
        let cl2 = [u[3], u[4], u[5], u[6]];
        match tx {
            [0x26] => Some(vec![0x44, 0x00]),
            [0x93, 0x20] => Some([&cl1[..], &[bcc(&cl1)]].concat()),
            [0x95, 0x20] => Some([&cl2[..], &[bcc(&cl2)]].concat()),
            [0x93, 0x70, ..] => Some(Self::with_crc(vec![0x04])),
            [0x95, 0x70, ..] => Some(Self::with_crc(vec![0x00])),
            [0x1B, a, b, c, d, ..] => {
                if [*a, *b, *c, *d] == self.pwd {
                    self.authed = true;
                    Some(Self::with_crc(vec![0x80, 0x80]))
                } else {
                    Some(vec![0x00])
                }
            }
            [0xA2, page, a, b, c, d, ..] => {
                if *page < 4 || !self.authed {
                    return Some(vec![0x00]);
                }
                self.pages[usize::from(*page)] = [*a, *b, *c, *d];
                Some(vec![0x0A])
            }
            [0x30, page, ..] => {
                if *page >= 4 && !self.authed {
                    return Some(vec![0x00]);
                }
                let mut v = Vec::new();
                for i in 0..4 {
                    v.extend_from_slice(&self.pages[(usize::from(*page) + i) % 45]);
                }
                Some(Self::with_crc(v))
            }
            _ => None,
        }
    }

    fn write_reg(&mut self, r: u8, v: u8) {
        match r {
            reg::FIFO_DATA => self.fifo_in.push(v),
            reg::FIFO_CONTROL if v & 0x10 != 0 => {
                self.fifo_in.clear();
                self.fifo_out.clear();
            }
            reg::IRQ0 | reg::IRQ1 if v & 0x80 == 0 => self.regs[usize::from(r)] &= !v,
            reg::COMMAND => {
                self.regs[0] = v;
                match v {
                    cmd::LOAD_PROTOCOL | cmd::IDLE | cmd::SOFT_RESET => {
                        self.regs[usize::from(reg::IRQ0)] |= 0x10;
                        self.fifo_in.clear();
                    }
                    cmd::TRANSCEIVE => {
                        let tx = core::mem::take(&mut self.fifo_in);
                        self.log.push(tx.clone());
                        if let Some(rx) = self.answer(&tx) {
                            // A 4-bit answer (ACK or NAK) is below the chip's minimum frame:
                            // the error flag and MinFrameErr, with the bits left in the FIFO.
                            if rx.len() == 1 && rx[0] <= 0x0F {
                                self.regs[usize::from(reg::ERROR)] = 0x10;
                                self.regs[usize::from(reg::IRQ0)] |= 0x02;
                            } else {
                                self.regs[usize::from(reg::ERROR)] = 0;
                                self.regs[usize::from(reg::IRQ0)] |= 0x04;
                            }
                            self.fifo_out = rx;
                        }
                    }
                    _ => {}
                }
            }
            _ => self.regs[usize::from(r)] = v,
        }
    }

    fn read_reg(&mut self, r: u8) -> u8 {
        match r {
            reg::FIFO_DATA => {
                if self.fifo_out.is_empty() {
                    0
                } else {
                    self.fifo_out.remove(0)
                }
            }
            reg::FIFO_LENGTH => u8::try_from(self.fifo_out.len()).unwrap(),
            _ => self.regs[usize::from(r)],
        }
    }
}

impl ErrorType for Fake {
    type Error = Nack;
}

impl I2c for Fake {
    async fn transaction(&mut self, address: u8, ops: &mut [Operation<'_>]) -> Result<(), Nack> {
        if address != ADDRESS {
            return Err(Nack);
        }
        for op in ops {
            match op {
                Operation::Write(bytes) => match bytes {
                    [r] => self.pointer = *r,
                    [r, v] => self.write_reg(*r, *v),
                    _ => panic!("unexpected write {bytes:?}"),
                },
                Operation::Read(buf) => {
                    for b in buf.iter_mut() {
                        *b = self.read_reg(self.pointer);
                    }
                }
            }
        }
        Ok(())
    }
}

struct NoDelay;
impl embedded_hal_async::delay::DelayNs for NoDelay {
    async fn delay_ns(&mut self, _ns: u32) {}
}

#[test]
fn a_tag_is_selected_and_its_protected_pages_need_the_password() {
    let mut bus = Fake::new();
    let mut r = Clrc663::new(NoDelay);
    assert_eq!(block_on(r.start(&mut bus)), Ok(0x18));
    assert_ne!(bus.regs[usize::from(reg::DRV_MOD)] & 0x08, 0, "field on");
    let tag = block_on(select(&mut r, &mut bus)).unwrap();
    assert_eq!(tag.atqa, [0x44, 0x00]);
    assert_eq!(tag.sak, 0x00);
    assert_eq!(tag.uid(), &bus.uid);

    let p0 = block_on(ntag::read(&mut r, &mut bus, 0)).unwrap();
    assert_eq!(p0[4..8], bus.uid[3..7]);
    assert_eq!(
        block_on(ntag::read(&mut r, &mut bus, 4)),
        Err(Error::Frame),
        "protected before authentication"
    );
    assert_eq!(
        block_on(ntag::pwd_auth(&mut r, &mut bus, [9, 9, 9, 9])),
        Err(Error::Frame),
        "wrong password is a NAK"
    );
    assert_eq!(
        block_on(ntag::pwd_auth(&mut r, &mut bus, [1, 2, 3, 4])),
        Ok([0x80, 0x80])
    );
    let p8 = block_on(ntag::read(&mut r, &mut bus, 8)).unwrap();
    assert_eq!(u32::from_le_bytes(p8[..4].try_into().unwrap()), 1234);
    // Reading never writes: no WRITE (0xA2) or COMPATIBILITY WRITE (0xA0) left the reader.
    assert!(
        bus.log
            .iter()
            .all(|f| !matches!(f.first(), Some(0xA2 | 0xA0)))
    );
}

#[test]
fn no_tag_times_out_and_no_reader_is_a_bus_error() {
    let mut bus = Fake::new();
    bus.present = false;
    let mut r = Clrc663::new(NoDelay);
    block_on(r.start(&mut bus)).unwrap();
    assert_eq!(block_on(select(&mut r, &mut bus)), Err(Error::Timeout));

    struct Absent;
    impl ErrorType for Absent {
        type Error = Nack;
    }
    impl I2c for Absent {
        async fn transaction(&mut self, _: u8, _: &mut [Operation<'_>]) -> Result<(), Nack> {
            Err(Nack)
        }
    }
    assert_eq!(block_on(r.start(&mut Absent)), Err(Error::Bus(Nack)));
}

#[test]
fn write_needs_the_password_and_lands_on_its_page() {
    let mut bus = Fake::new();
    let mut r = Clrc663::new(NoDelay);
    block_on(r.start(&mut bus)).unwrap();
    block_on(select(&mut r, &mut bus)).unwrap();
    let value = 0x0102_0304u32.to_le_bytes();
    assert_eq!(
        block_on(ntag::write(&mut r, &mut bus, 8, value)),
        Err(Error::Frame),
        "NAK before authentication"
    );
    assert_eq!(bus.pages[8], 1234u32.to_le_bytes(), "unchanged after a NAK");
    block_on(ntag::pwd_auth(&mut r, &mut bus, [1, 2, 3, 4])).unwrap();
    assert_eq!(block_on(ntag::write(&mut r, &mut bus, 8, value)), Ok(()));
    assert_eq!(bus.pages[8], value);
    let back = block_on(ntag::read(&mut r, &mut bus, 8)).unwrap();
    assert_eq!(back[..4], value);
    // The frame on the air: command, page, data, CRC_A.
    let frame = bus
        .log
        .iter()
        .rev()
        .find(|f| f.first() == Some(&0xA2))
        .unwrap();
    assert_eq!(frame[..6], [0xA2, 8, 4, 3, 2, 1]);
    assert_eq!(crc_a(&frame[..6]), [frame[6], frame[7]]);
}
