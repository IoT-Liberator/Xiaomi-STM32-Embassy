//! The Elite takes a new application itself. What it leaves in the flash is what its
//! original firmware leaves there for the loader, which is not here: the file as it
//! came from 0x08040000 on, and a mark at 0x08004000 only behind a whole and right one.
//! Without the mark the application that runs starts again.

mod image;

use cortexsim_core::cpu::Memory;
use cortexsim_core::mcu::Stop;
use cortexsim_purifier::board::AfterReset;
use cortexsim_purifier::cosim::cut_power;
use cortexsim_purifier::product::{ProductBoard, ProductOptions, MEB1};

const AREA: u32 = 0x0804_0000;
const MARK: u32 = 0x0800_4000;
/// In the area, from an earlier update.
const OLD: u32 = 0x1234_5678;
const OWN: u32 = 0x0800_8000;
const ACK: u8 = 0x06;
const NAK: u8 = 0x15;
const CAN: u8 = 0x18;

struct Unit {
    b: ProductBoard,
    /// Bytes of the link that a scenario has seen.
    seen: usize,
}

fn crc32(data: &[u8]) -> u32 {
    data.iter().fold(0, |crc, byte| (0..8).fold(crc ^ u32::from(*byte), |c, _| c >> 1 ^ (c & 1) * 0xEDB8_8320))
}
fn crc16(data: &[u8]) -> u16 {
    data.iter().fold(0, |crc, byte| (0..8).fold(crc ^ u16::from(*byte) << 8, |c, _| c << 1 ^ (c >> 15) * 0x1021))
}

/// A file with that much made-up code.
fn file(code: usize) -> Vec<u8> {
    let mut app: Vec<u8> = (0..code).map(|i| (i * 31 >> 3) as u8).collect();
    app[..4].copy_from_slice(&0x2000_1000u32.to_le_bytes());
    app[4..8].copy_from_slice(&(OWN + 0x101).to_le_bytes());
    let mut f = [crc32(&app), code as u32].iter().flat_map(|w| w.to_le_bytes()).collect::<Vec<u8>>();
    f.extend(app);
    seal(f)
}
fn seal(mut f: Vec<u8>) -> Vec<u8> {
    f.extend(crc32(&f).to_le_bytes());
    f
}

fn block(number: usize, data: &[u8]) -> Vec<u8> {
    let mut data = data.to_vec();
    data.resize(128, 0x1A);
    let mut b = vec![1, number as u8, !(number as u8)];
    b.extend(&data);
    b.extend(crc16(&data).to_be_bytes());
    b
}

impl Unit {
    /// Running, with the fan on.
    fn new() -> Option<Self> {
        let o = ProductOptions { pms_control: true, filter_tag: true, after_reset: AfterReset::Boot, ..Default::default() };
        let mut u = Unit { b: image::board(&MEB1, o)?, seen: 0 };
        // Left there by an earlier update.
        for (i, word) in [0xAAAA_AAAAu32, 1, 2].into_iter().enumerate() {
            u.b.mcu.load(&word.to_le_bytes(), MARK + 4 * i as u32);
        }
        for at in [AREA, AREA + 0x3_0000] {
            u.b.mcu.load(&OLD.to_le_bytes(), at);
        }
        u.run(8000);
        u.b.host.queue.push_back("down set_properties 2 1 true".into());
        u.run(3000);
        assert!(u.clock() > 0, "the fan runs");
        Some(u)
    }
    fn run(&mut self, ms: u64) {
        assert_eq!(self.b.run_ms(ms), Stop::Reached);
        let e = self.b.mcu.sys.strict.errors.borrow();
        assert!(e.is_empty(), "unmapped/unmodelled: {:?}", &e[..e.len().min(4)]);
    }
    fn clock(&self) -> u32 {
        self.b.fan.borrow().clock_hz()
    }
    fn word(&self, at: u32) -> u32 {
        self.b.mcu.mem.read32(at)
    }
    fn send(&mut self, bytes: &[u8]) {
        self.b.mcu.sys.p.f4.uart_rx.borrow_mut()[1].extend(bytes);
    }
    /// What has come since the last call, waiting for the first byte.
    fn answer(&mut self, limit_ms: u64) -> Vec<u8> {
        for _ in 0..limit_ms {
            if self.b.serial[1].len() > self.seen {
                break;
            }
            self.run(1);
        }
        let new = self.b.serial[1][self.seen..].iter().map(|b| b.1).collect();
        self.seen = self.b.serial[1].len();
        new
    }
    /// Offer a file. The simulated host is out of it from then on.
    fn offer(&mut self) {
        self.b.host.queue.push_back("down update_fw auto".into());
        while !self.b.host.queue.is_empty() {
            self.run(20);
        }
        self.b.opts.host_step_ms = 0;
        self.run(60);
        self.seen = self.b.serial[1].len();
        assert_eq!(self.clock(), 0, "the fan stops first");
        for pin in [(2, 11), (1, 3), (3, 2)] {
            assert!(!self.b.mcu.sys.p.f4.level(pin.0, pin.1), "plasma, UV and the motor's supply are off");
        }
    }
    /// Up to the request for the first block.
    fn ready(&mut self) {
        let mut line = self.answer(6000);
        self.run(5);
        line.extend(self.answer(0));
        assert_eq!(line, b"result \"ready\"\r");
        self.send(b"ok\r");
        assert_eq!(self.answer(200), b"C");
    }
    fn blocks(&mut self, f: &[u8]) {
        for (i, data) in f.chunks(128).enumerate() {
            self.send(&block(i + 1, data));
            assert_eq!(self.answer(100), [ACK], "block {i}");
        }
    }
    /// The file is in the flash, and the mark says so or not.
    fn check(&self, f: &[u8], marked: bool, why: &str) {
        let at = |i: usize| (self.word(AREA + (i as u32 & !3)) >> (8 * (i % 4))) as u8;
        if marked {
            assert!(f.iter().enumerate().all(|(i, b)| at(i) == *b), "{why}: the file in the flash");
            assert_eq!([0, 4, 8].map(|o| self.word(MARK + o)), [0xAAAA_AAAA, u32::MAX, u32::MAX], "{why}: the mark");
        } else {
            assert_eq!([0, 4, 8].map(|o| self.word(MARK + o)), [u32::MAX; 3], "{why}: no mark, not even an old one");
        }
    }
    /// The application runs again as before, by a wanted reset.
    fn runs_again(&mut self, own: &[u32], why: &str) {
        self.b.opts.host_step_ms = 20;
        self.run(12_000);
        assert!(self.clock() > 0, "{why}: the application starts again in its mode");
        assert_eq!(self.own(), own, "{why}: our own area");
    }
    fn own(&self) -> Vec<u32> {
        (OWN..AREA).step_by(4).map(|a| self.word(a)).collect()
    }
}

/// The whole of our own packed file, or a small one for a build that is not packed.
#[test]
fn takes_a_file_and_marks_it() {
    let Some(mut u) = Unit::new() else { return };
    let (f, own) = (image::file().unwrap_or_else(|| file(5000)), u.own());
    u.offer();
    u.ready();
    u.blocks(&f);
    u.check(&f, false, "before the end");
    u.send(&[4]);
    assert_eq!(u.answer(100), [ACK]);
    u.run(1500);
    assert_eq!(u.b.reset_log.iter().map(|r| r.1).collect::<Vec<_>>(), ["SYSRESETREQ"]);
    u.check(&f, true, "a whole file");
    u.runs_again(&own, "a whole file");
}

/// Each of these leaves no mark, and the unit runs on.
#[test]
fn marks_nothing_else() {
    let good = file(3000);
    let damaged = |at: usize| {
        let mut f = good.clone();
        f[at] ^= 1;
        f
    };
    let resealed = |change: &dyn Fn(&mut Vec<u8>)| {
        let mut f = good[..good.len() - 4].to_vec();
        change(&mut f);
        seal(f)
    };
    let mut longer = good.clone();
    longer.extend([0x1A; 200]);
    let files: Vec<(&str, Vec<u8>)> = vec![
        ("damaged code", damaged(1000)),
        ("damaged end", damaged(good.len() - 1)),
        ("wrong sum of the code", resealed(&|f| f[0] ^= 1)),
        ("wrong length", resealed(&|f| f[4] ^= 4)),
        ("impossible length", resealed(&|f| f[4..8].fill(0xFF))),
        ("no stack", resealed(&|f| {
            f[8..12].fill(0xFF);
            let c = crc32(&f[8..]);
            f[..4].copy_from_slice(&c.to_le_bytes());
        })),
        ("half a file", good[..1500].to_vec()),
        ("bytes behind it", longer),
        ("nothing", vec![]),
    ];
    for (why, f) in files {
        let Some(mut u) = Unit::new() else { return };
        let own = u.own();
        u.offer();
        u.ready();
        u.blocks(&f);
        u.send(&[4]);
        let mut said = u.answer(100);
        assert_eq!(said[0], ACK, "{why}");
        u.run(400);
        said.extend(u.answer(1));
        assert!(said.windows(9).any(|w| w == b"boot fail"), "{why}: it says so");
        u.run(1500);
        assert_eq!(u.b.reset_log.len(), 1, "{why}");
        u.check(&f, false, why);
        u.runs_again(&own, why);
    }
}

/// What can happen to single blocks.
#[test]
fn asks_again_for_a_disturbed_block() {
    let Some(mut u) = Unit::new() else { return };
    let f = file(3000);
    u.offer();
    u.ready();
    for (i, data) in f.chunks(128).enumerate() {
        let b = block(i + 1, data);
        match i {
            3 => {
                let mut bad = b.clone();
                bad[70] ^= 4;
                u.send(&bad);
                assert_eq!(u.answer(200), [NAK], "disturbed");
            }
            5 => {
                u.send(&b[..60]);
                assert_eq!(u.answer(300), [NAK], "half of it");
            }
            7 => {
                // The answer got lost, and the sender repeats.
                u.send(&block(i, f.chunks(128).nth(i - 1).unwrap()));
                assert_eq!(u.answer(100), [ACK], "the one before");
            }
            9 => {
                u.send(&block(i + 2, &[0; 128]));
                assert_eq!(u.answer(200), [NAK], "not the next one");
            }
            _ => {}
        }
        u.send(&b);
        assert_eq!(u.answer(100), [ACK], "block {i}");
    }
    u.send(&[4]);
    u.run(1500);
    u.check(&f, true, "after all that");
}

/// A host that goes silent, gives up or has too much. The application starts again.
#[test]
fn gives_up() {
    for why in ["no ok", "silent", "silent in the middle", "cancelled", "too long"] {
        let Some(mut u) = Unit::new() else { return };
        let own = u.own();
        u.offer();
        if why == "no ok" {
            u.run(6500);
        } else {
            u.ready();
            match why {
                "too long" => {
                    let f = vec![0x55; 0x4_0000];
                    u.blocks(&f);
                    u.send(&block(0x801, &[0x55; 128]));
                    assert_eq!(u.answer(100)[0], CAN, "{why}");
                }
                "cancelled" => {
                    u.blocks(&file(1000));
                    u.send(&[CAN; 2]);
                }
                _ => {
                    if why != "silent" {
                        u.blocks(&file(1000));
                    }
                    u.run(3500);
                    let asked = u.answer(1);
                    let end = asked.iter().position(|b| *b != NAK).unwrap();
                    assert_eq!((end, &asked[end..end + 3]), (20, &[CAN; 3][..]), "{why}");
                }
            }
            u.run(200);
        }
        assert_eq!(u.b.reset_log.len(), 1, "{why}");
        u.check(&[], false, why);
        u.runs_again(&own, why);
    }
}

/// The power goes at any moment. Without the mark the old application starts, and the
/// mark is only there with the whole file.
#[test]
fn survives_a_power_cut() {
    std::thread::scope(|scope| {
        // Milliseconds after the offer: in the erases, the transfer, its end.
        for part in 0..4 {
            scope.spawn(move || {
                for cut in (0..36).filter(|c| c % 4 == part) {
                    let Some(mut u) = Unit::new() else { return };
                    let (f, own) = (file(2000), u.own());
                    u.offer();
                    if cut < 8 {
                        // The old mark goes first.
                        u.run(25 * cut + 1);
                    } else if cut < 16 {
                        // Two seconds of erasing.
                        u.run(250 * (cut - 8) + 207);
                    } else {
                        u.ready();
                        if cut < 20 {
                            u.blocks(&f[..128 * (cut as usize - 15)]);
                        } else {
                            u.blocks(&f);
                            u.send(&[4]);
                            // Checksums, erase of the mark's sector, mark, reset.
                            u.run(25 * (cut - 20) + 1);
                        }
                    }
                    let before = u.word(AREA + 0x3_0000);
                    let table = u.b.start;
                    cut_power(&mut u.b.mcu, table);
                    if u.word(MARK) == 0xAAAA_AAAA {
                        // The old one, before the area is touched, or the new one.
                        if u.word(AREA) == OLD {
                            assert_eq!(before, OLD, "cut {cut}: an old mark on a damaged area");
                        } else {
                            u.check(&f, true, &format!("cut {cut}"));
                        }
                    }
                    u.runs_again(&own, &format!("cut {cut}"));
                }
            });
        }
    });
}

/// While it erases the MCU does not listen. What the host sends then is not its answer.
#[test]
fn ignores_what_came_during_the_erase() {
    for (sent, at_ms) in [(&b"down none\r"[..], 300), (b"x", 1500), (b"down none\r", 2199)] {
        let Some(mut u) = Unit::new() else { return };
        u.offer();
        u.run(at_ms);
        u.send(sent);
        u.ready();
        let f = file(1000);
        u.blocks(&f);
        u.send(&[4]);
        u.run(1500);
        u.check(&f, true, "sent during the erase");
    }
}

/// A hang in the middle ends with the watchdog and is no stop that counts.
#[test]
fn a_hang_in_the_transfer_ends() {
    let Some(mut u) = Unit::new() else { return };
    let own = u.own();
    u.offer();
    u.ready();
    u.blocks(&file(1000));
    u.b.mcu.mem.write32(0x2001_0000, 0xE7FE_E7FE);
    u.b.mcu.cpu.regs.r[15] = 0x2001_0000;
    u.run(40_000);
    assert_eq!(u.b.reset_log.iter().map(|r| r.1).collect::<Vec<_>>(), ["IWDG"]);
    u.check(&[], false, "a hang");
    u.runs_again(&own, "a hang");
}
