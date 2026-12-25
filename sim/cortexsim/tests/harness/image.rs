//! The firmware under test, as `cargo xtask sim` names it: SIM_BOARD is the board, SIM_FILE
//! the packed file, the bytes that go onto a unit, and SIM_ELF gives the names of its
//! symbols and log messages. Without SIM_FILE the program in the ELF runs.

use cortexsim_purifier::elf::Elf;
use cortexsim_purifier::product::{Product, ProductBoard, ProductOptions};

fn read(var: &str) -> Option<Vec<u8>> {
    std::env::var(var).ok().map(|p| std::fs::read(&p).unwrap_or_else(|e| panic!("{var}={p}: {e}")))
}

/// The boards, in the order of the table in docs/FUNCTIONS.md.
pub const BOARDS: [&str; 5] = ["mb3", "meb1", "mb5", "vb4", "za1"];

/// The board of this run.
pub fn board_id() -> &'static str {
    let board = std::env::var("SIM_BOARD").expect("SIM_BOARD is not set");
    BOARDS.into_iter().find(|b| *b == board).expect("no such board")
}

/// The packed file. None for a build with a deliberate defect, which is never packed.
pub fn file() -> Option<Vec<u8>> {
    read("SIM_FILE")
}

/// The ELF of this board. A scenario of another one does not belong in this run.
pub fn elf(id: &str) -> Vec<u8> {
    assert_eq!(board_id(), id, "a scenario of another board");
    read("SIM_ELF").expect("SIM_ELF is not set")
}

/// One of the four boards with its packed file, or with the program in the ELF.
pub fn board(p: &'static Product, o: ProductOptions) -> ProductBoard {
    let elf = elf(p.id);
    let Some(file) = file() else {
        return ProductBoard::new(p, &elf, o).expect("board");
    };
    let mut b = ProductBoard::from_transfer(p, &file, o).expect("board");
    b.elf.symbols = Elf::parse(&elf).expect("ELF").symbols;
    b
}
