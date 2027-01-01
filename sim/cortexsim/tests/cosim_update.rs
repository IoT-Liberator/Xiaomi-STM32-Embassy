//! Exercise the full 3H MCU update using the CortexSim stdio server and
//! the radio firmware's update-host process. Inputs are project-built only.
//!
//! Port of CortexSim tools/test_cosim_update.py at 72932f29 (MIT).
//! Run explicitly with `cargo test --release --test cosim_update -- --ignored`.

#[path = "cosim_update/images.rs"]
mod images;
#[path = "protocol/peer.rs"]
mod peer;
#[path = "cosim_update/wire.rs"]
mod wire;

use images::{
    Image, Inputs, APP_VECTORS, BOOT_SIZE, FLAG, FLASH, PRIMARY, PRIMARY_SIZE, SECONDARY,
    SECONDARY_SIZE,
};
use peer::Peer;
use std::path::PathBuf;
use std::process::Command;
use wire::Cosim;

const VTOR: u32 = 0xe000_ed08;
const COPY_MIDDLE: u32 = 0x0801_5c00;
const COPY_MS: u64 = 8_000;
const TRANSFER_QUANTUM_MS: u64 = 2;
const QUANTUM_MS: u64 = 20;
const LINK_TRANSFER: u8 = 2;
const LINK_ENDED: u8 = 3;
const EXT_ARMED: u8 = 2;
const SENDER_BLOCKS: u8 = 2;
const SENDER_SENT: u8 = 4;
const SENDER_STOPPED: u8 = 5;
const BOOT_OBSERVED: u8 = 3;
const BOOT_CONFIRMED: u8 = 4;
const BOOT_MISMATCH: u8 = 5;

#[derive(Default, Debug)]
struct Status {
    phase: u8,
    ext: u8,
    sender: u8,
    error: u8,
    percent: u8,
    boot: u8,
    version: String,
}

impl Status {
    fn parse(reply: &str) -> (&str, Self) {
        let mut fields = reply.split_whitespace();
        let data = fields.next().expect("missing host UART response");
        let fields: std::collections::BTreeMap<_, _> = fields
            .map(|pair| pair.split_once('=').expect("invalid host status item"))
            .collect();
        let number = |name| {
            fields
                .get(name)
                .unwrap_or_else(|| panic!("missing host status: {name}"))
                .parse()
                .unwrap_or_else(|_| panic!("invalid host status number: {name}"))
        };
        let status = Self {
            phase: number("phase"),
            ext: number("ext"),
            sender: number("sender"),
            error: number("error"),
            percent: number("percent"),
            boot: number("boot"),
            version: fields
                .get("version")
                .expect("missing host version")
                .to_string(),
        };
        (data, status)
    }
}

struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
        std::fs::create_dir_all(&root).expect("create test scratch root");
        let dir = root.join(format!("cosim-update-{}-{name}", std::process::id()));
        std::fs::create_dir(&dir).expect("create private test scratch");
        Self(dir)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct Unit {
    // Drop both processes before the scratch slot they consume.
    host: Peer,
    mcu: Cosim,
    _scratch: Scratch,
    inputs: Inputs,
    now_ms: u64,
    flowing: bool,
    sent: Vec<u8>,
    status: Status,
    last_byte_ns: u64,
    silence: (u64, u64),
}

impl Unit {
    fn power_on_with(image: Image, test: &str) -> Self {
        let inputs = Inputs::read();
        let scratch = Scratch::new(test);
        let stock = scratch.0.join("stock-standin.slot.bin");
        std::fs::write(&stock, &inputs.standin).expect("write scratch stand-in image");
        let host = Peer::spawn(
            Command::new(&inputs.host)
                .arg(&inputs.package)
                .arg(stock)
                .arg(&inputs.public_point),
            "radio update host",
        );
        let mcu = Cosim::open(
            Peer::spawn(&mut Command::new(&inputs.server), "CortexSim stdio server"),
            &inputs.flash(image),
            FLASH,
        );
        Self {
            host,
            mcu,
            _scratch: scratch,
            inputs,
            now_ms: 0,
            flowing: false,
            sent: Vec::new(),
            status: Status::default(),
            last_byte_ns: 0,
            silence: (0, 0),
        }
    }

    fn quantum(&mut self) {
        let ms = if self.flowing {
            TRANSFER_QUANTUM_MS
        } else {
            QUANTUM_MS
        };
        self.mcu.run(ms);
        self.now_ms += ms;
        let stamped = self.mcu.take_stamped();
        let mut received = Vec::with_capacity(stamped.len());
        for (at_ns, byte) in stamped {
            let silence = at_ns
                .checked_sub(self.last_byte_ns)
                .expect("UART timestamps moved backwards");
            self.silence = self.silence.max((silence, self.last_byte_ns));
            self.last_byte_ns = at_ns;
            received.push(byte);
        }
        self.sent.extend_from_slice(&received);
        let data = if received.is_empty() {
            "-".to_owned()
        } else {
            wire::hex(&received)
        };
        let reply = self.host.ask(&format!("step {} {data}", self.now_ms));
        let (output, status) = Status::parse(&reply);
        if output != "-" {
            self.mcu.send(output);
        }
        self.flowing = !received.is_empty() && output != "-" && status.sender == SENDER_BLOCKS;
        self.status = status;
    }

    fn run_until(&mut self, what: &str, budget_ms: u64, mut done: impl FnMut(&mut Self) -> bool) {
        let deadline = self.now_ms + budget_ms;
        while self.now_ms < deadline {
            self.quantum();
            if done(self) {
                return;
            }
        }
        let tail = &self.sent[self.sent.len().saturating_sub(64)..];
        panic!(
            "{what} not reached within {budget_ms} ms; {:?}; MCU UART tail {:?}",
            self.status,
            String::from_utf8_lossy(tail)
        );
    }

    fn count_sent(&self, pattern: &[u8]) -> usize {
        self.sent
            .windows(pattern.len())
            .filter(|window| *window == pattern)
            .count()
    }

    fn flag(&mut self) -> u8 {
        self.mcu.read(FLAG, 1)[0]
    }

    fn holds(&mut self, staged: bool, image: Image) -> bool {
        let (base, size) = if staged {
            (SECONDARY, SECONDARY_SIZE)
        } else {
            (PRIMARY, PRIMARY_SIZE)
        };
        let expected = self.inputs.slot(image);
        let actual = self.mcu.read(base, size);
        let padded = if staged {
            expected.len().next_multiple_of(128)
        } else {
            expected.len()
        };
        actual[..expected.len()] == *expected
            && actual[expected.len()..padded].iter().all(|&b| b == 0x1a)
            && actual[padded..].iter().all(|&b| b == 0xff)
    }

    fn standin_is_running(&mut self) {
        self.sent.clear();
        self.run_until("stand-in polls and VTOR", 3_000 + COPY_MS, |u| {
            u.count_sent(b"get_down\r") >= 3 && u.mcu.register(VTOR) == u64::from(APP_VECTORS)
        });
        assert_ne!(self.status.ext, EXT_ARMED);
        assert!(
            self.holds(false, Image::Standin),
            "primary is not the stand-in"
        );
        assert_eq!(self.flag(), 0);
    }

    fn candidate_is_running(&mut self) {
        self.sent.clear();
        self.run_until("service 91 and a version", 15_000 + COPY_MS, |u| {
            u.status.ext == EXT_ARMED && u.status.version != "-"
        });
        assert!(
            self.holds(false, Image::Candidate),
            "primary is not the candidate"
        );
        assert_eq!(self.flag(), 0);
    }

    fn install(&mut self, image: Image) {
        let offer = image.offer();
        assert_eq!(
            self.host.ask(&format!("install {offer} {}", self.now_ms)),
            "ok"
        );
    }

    fn transfer_complete(&mut self) {
        self.run_until("link ended", 90_000, |u| u.status.phase == LINK_ENDED);
        assert_eq!(
            (self.status.sender, self.status.error, self.status.percent),
            (SENDER_SENT, 0, 100)
        );
    }

    fn report_silence(&self, scenario: &str) {
        let (ns, at) = self.silence;
        eprintln!(
            "{scenario}: silence {:.1} ms starting at {:.1} ms",
            ns as f64 / 1e6,
            at as f64 / 1e6
        );
        assert!(
            ns > 3_000_000_000,
            "copy must leave the MCU UART silent for more than 3 s"
        );
    }

    fn bootloader_untouched(&mut self) {
        assert!(
            self.mcu.read(FLASH, BOOT_SIZE) == self.inputs.boot,
            "bootloader changed"
        );
        assert!(
            self.mcu
                .read(FLAG + 1, 0x3fff)
                .iter()
                .all(|&byte| byte == 0xff),
            "unexpected write outside the flag byte"
        );
    }

    fn close(mut self) {
        self.mcu.close();
        self.host.write("quit");
        self.host.close();
    }
}

#[test]
#[ignore = "requires CortexSim server and development OTA input artifacts"]
fn upgrade() {
    let mut unit = Unit::power_on_with(Image::Standin, "upgrade");
    unit.standin_is_running();
    unit.sent.clear();
    unit.install(Image::Candidate);
    unit.transfer_complete();
    assert_eq!(unit.count_sent(b"result "), 2);
    unit.silence = (0, 0);
    unit.candidate_is_running();
    unit.report_silence("upgrade");
    // Match the source test: upgrading must reach a verdict; the stronger
    // radio boot confirmation is checked by the paired radio suite.
    unit.run_until("radio boot verdict", 15_000, |u| {
        matches!(
            u.status.boot,
            BOOT_OBSERVED | BOOT_CONFIRMED | BOOT_MISMATCH
        )
    });
    eprintln!("upgrade: radio boot verdict {}", unit.status.boot);
    assert!(
        unit.holds(true, Image::Candidate),
        "staging is not the candidate"
    );
    unit.bootloader_untouched();
    unit.close();
}

#[test]
#[ignore = "requires CortexSim server and development OTA input artifacts"]
fn downgrade() {
    let mut unit = Unit::power_on_with(Image::Candidate, "downgrade");
    unit.candidate_is_running();
    unit.sent.clear();
    unit.install(Image::Standin);
    unit.run_until("transfer with update flag", 12_000, |u| {
        u.status.phase == LINK_TRANSFER && u.flag() != 0
    });
    unit.transfer_complete();
    assert_eq!(unit.count_sent(b"result "), 1);
    unit.silence = (0, 0);
    unit.standin_is_running();
    unit.report_silence("downgrade");
    unit.run_until("stand-in observed without service 91", 15_000, |u| {
        u.status.boot == BOOT_OBSERVED
    });
    assert!(
        unit.holds(true, Image::Standin),
        "staging is not the stand-in"
    );
    unit.bootloader_untouched();
    unit.close();
}

#[test]
#[ignore = "requires CortexSim server and development OTA input artifacts"]
fn round_trip_without_a_power_cycle() {
    // All three transfers share one running radio and MCU. A valid slot or a
    // fresh model announcement cannot substitute for the sender's EOT ACK.
    let mut unit = Unit::power_on_with(Image::Standin, "round-trip");
    unit.standin_is_running();
    for image in [Image::Candidate, Image::Standin, Image::Candidate] {
        eprintln!("{} at {} ms", image.offer(), unit.now_ms);
        unit.install(image);
        unit.transfer_complete();
        match image {
            Image::Standin => unit.standin_is_running(),
            Image::Candidate => unit.candidate_is_running(),
        }
        assert!(unit.holds(true, image));
        unit.bootloader_untouched();
    }
    unit.close();
}

#[test]
#[ignore = "requires CortexSim server and development OTA input artifacts"]
fn power_cut_during_transfer() {
    let mut unit = Unit::power_on_with(Image::Candidate, "power-cut-transfer");
    unit.candidate_is_running();
    unit.install(Image::Standin);
    unit.run_until("40% of transfer", 30_000, |u| {
        u.status.phase == LINK_TRANSFER && u.status.percent >= 40
    });
    unit.mcu.power_cut();
    assert_eq!(unit.flag(), 0xff);
    unit.run_until("link ended", 40_000, |u| u.status.phase == LINK_ENDED);
    assert_eq!(unit.status.sender, SENDER_STOPPED);
    unit.run_until("flag cleared", 30_000, |u| u.flag() == 0);
    unit.candidate_is_running();
    assert!(
        !unit.holds(true, Image::Standin),
        "interrupted transfer completed"
    );
    unit.install(Image::Standin);
    unit.transfer_complete();
    unit.standin_is_running();
    unit.bootloader_untouched();
    unit.close();
}

#[test]
#[ignore = "requires CortexSim server and development OTA input artifacts"]
fn power_cut_during_copy() {
    let mut unit = Unit::power_on_with(Image::Standin, "power-cut-copy");
    unit.standin_is_running();
    unit.install(Image::Candidate);
    unit.transfer_complete();
    unit.mcu.trap(COPY_MIDDLE);
    unit.run_until("trap during slot copy", 2_000 + COPY_MS, |u| u.mcu.trapped);
    assert!(unit.mcu.halted);
    assert!(
        unit.holds(true, Image::Candidate),
        "staging is not the candidate"
    );
    assert!(!unit.holds(false, Image::Candidate) && !unit.holds(false, Image::Standin));
    unit.mcu.power_cut();
    unit.candidate_is_running();
    assert!(
        unit.holds(true, Image::Candidate),
        "recovery changed staging"
    );
    unit.bootloader_untouched();
    unit.close();
}
