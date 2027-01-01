//! Inputs from `cargo xtask sim`: SIM_PRODUCT is the exact product selector.
//! SIM_FILE contains the unsigned packed image and SIM_ELF
//! supplies symbols and log messages. Without SIM_FILE the ELF runs directly.
//! Packed scenarios use the independently expected reference board for simulation.

use super::{
    log::Log,
    profile::{hz, FIRST_START_MS},
    sim::{MiioLink, Sim, SlotSim, TransferSim},
};
use cortexsim_purifier::product::{Product, ProductBoard, ProductOptions};
use cortexsim_purifier::{
    board::{Board, Options},
    devices::fan::FanParams,
    elf::{Elf, Segment},
};

fn read(var: &str) -> Option<Vec<u8>> {
    std::env::var(var)
        .ok()
        .map(|p| std::fs::read(&p).unwrap_or_else(|e| panic!("{var}={p}: {e}")))
}

/// The exact product selected by xtask, used for image and radio identity checks.
pub fn selected_model() -> purifier_profiles::Model {
    // Direct runners using the original xtask environment still pass the
    // product selector under SIM_BOARD. Never substitute a hardware ID.
    std::env::var_os("SIM_PRODUCT")
        .or_else(|| std::env::var_os("SIM_BOARD"))
        .expect("SIM_PRODUCT is not set")
        .into_string()
        .expect("product selector must be UTF-8")
        .parse()
        .expect("no such product")
}

/// The reference board expected by the fixture, used for scenario registers
/// and peripherals. Use `selected_model()` when the test needs the exact selector.
pub fn reference_board_id() -> &'static str {
    let selected = selected_model();
    let fixture = super::profile::product(selected);
    let routed = selected.hardware().reference().id();
    assert_eq!(
        routed,
        fixture.assembly,
        "{}: production assembly disagrees with the simulator fixture",
        selected.id()
    );
    fixture.assembly
}

/// The packed file. None for a build with a deliberate defect, which is never packed.
pub fn file() -> Option<Vec<u8>> {
    read("SIM_FILE")
}

/// The ELF of this board. A scenario of another one does not belong in this run.
pub fn elf(reference_board: &str) -> Vec<u8> {
    assert_eq!(
        reference_board_id(),
        reference_board,
        "a scenario of another board"
    );
    read("SIM_ELF").expect("SIM_ELF is not set")
}

/// CortexSim decodes a product transfer before loading its code.
fn board(p: &'static Product, o: ProductOptions) -> ProductBoard {
    let elf = elf(p.id);
    let Some(file) = file() else {
        return ProductBoard::new(p, &elf, o).expect("board");
    };
    let mut b = ProductBoard::from_transfer(p, &file, o).expect("board");
    // Execute the packed bytes. The paired ELF also carries absolute
    // linker markers such as the two bounds of the simulated stack.
    let metadata = Elf::parse(&elf).expect("ELF");
    b.elf.symbols = metadata.symbols;
    b.elf.markers = metadata.markers;
    b
}

/// With a blank EEPROM (including the stock marker on the 4 and 4 Pro),
/// the particle sensor sends only what the scenario injects.
pub fn transfer_with_manual_particles(id: &str) -> TransferSim {
    transfer_with(id, |o| o.pms_period_ms = 0)
}

pub fn transfer_with(id: &str, f: impl FnOnce(&mut ProductOptions)) -> TransferSim {
    let p = Product::by_id(id).unwrap();
    // The sensor sleeps until the firmware raises its line, as on a unit.
    let mut o = ProductOptions {
        pms_control: true,
        ..Default::default()
    };
    f(&mut o);
    Sim {
        log: None,
        b: board(p, o),
        id: p.id,
    }
}

/// With a filter tag.
pub fn transfer_with_tag(id: &str, f: impl FnOnce(&mut ProductOptions)) -> TransferSim {
    transfer_with(id, |o| {
        o.filter_tag = true;
        f(o);
    })
}

/// No host on the MIIO link. Clean air keeps the Auto demand constant.
pub fn slot_without_host() -> SlotSim {
    let s = slot_with(|o| o.host_step_ms = 0);
    s.b.pms.borrow_mut().pm25 = 0;
    s
}

/// The MIIO host answers every 20 ms.
pub fn slot_with_host() -> SlotSim {
    slot_with(|_| {})
}

/// A constant minimum Auto speed for scenarios that exercise controls other than air quality.
pub fn slot_with_clean_air() -> SlotSim {
    let s = slot_with_host();
    s.b.pms.borrow_mut().pm25 = 0;
    s
}

/// The link can come up before the saved ON has been read. Wait for
/// actual fan drive before testing gestures or events that require power.
pub fn running_slot() -> SlotSim {
    let mut s = slot_with_clean_air();
    s.establish();
    s.wait_for_clock(hz::LOWEST, FIRST_START_MS)
        .expect("fan did not start");
    s
}

/// Its settings memory is that of a unit that was on, unless the scenario brings its own.
pub fn slot_with(f: impl FnOnce(&mut Options)) -> SlotSim {
    let symbols = elf("mb3");
    let mut o = Options {
        fan: FanParams::bench_3h(),
        ..Options::default()
    };
    f(&mut o);
    let mut elf = Elf::parse(&symbols).expect("ELF");
    if let Some(data) = file() {
        elf.segments = vec![Segment { paddr: SLOT, data }];
    }
    let log = Log::from_elf(&symbols, &elf);
    let used = o.eeprom.is_none();
    let b = Board::from_image(elf, SLOT + 0x200, o).expect("board");
    if used {
        store_word(&b, POWER_WORD, 1);
    }
    Sim {
        b,
        id: "mb3",
        log: Some(log),
    }
}

/// Where the settings memory keeps on or off.
pub const POWER_WORD: usize = 0x01E0;

pub fn store_word(b: &Board, at: usize, value: u32) {
    for (i, byte) in value.to_le_bytes().into_iter().enumerate() {
        b.ee.borrow_mut().poke(at + i, byte);
    }
}

/// Where the packed file goes, header first.
const SLOT: u32 = 0x0800_C000;
