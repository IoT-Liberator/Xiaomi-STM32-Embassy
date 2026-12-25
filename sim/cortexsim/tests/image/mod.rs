//! The image under test, for the boards other than the 3H.
#![allow(dead_code)]

use cortexsim_purifier::elf::{Elf, Segment};
use cortexsim_purifier::product::{Product, ProductBoard, ProductOptions};

fn read(var: &str) -> Option<Vec<u8>> {
    std::env::var(var).ok().map(|p| std::fs::read(&p).unwrap_or_else(|e| panic!("{var}={p}: {e}")))
}

/// The packed file, the bytes that go onto a unit. None for a build with a
/// deliberate defect, which is never packed.
pub fn file() -> Option<Vec<u8>> {
    read("SIM_FILE")
}

/// The board with its packed file, or with the program in the ELF. The ELF gives
/// the names of the symbols.
pub fn board(p: &'static Product, o: ProductOptions) -> Option<ProductBoard> {
    if std::env::var("SIM_BOARD").as_deref() != Ok(p.id) {
        eprintln!("skipped: SIM_BOARD is not {}", p.id);
        return None;
    }
    let elf = read("SIM_ELF").expect("SIM_ELF is not set");
    let Some(file) = file() else {
        // What packing adds to a program that boards share: the name of the board. It
        // starts from its own vectors here.
        let (at, start) = if matches!(p.id, "meb1" | "mb5a") { (0x0803_FFE8, 0x0800_C400) } else { (0x0803_BC78, 0x0800_8000) };
        let mut elf = Elf::parse(&elf).expect("ELF");
        let mut name = format!("{} stock-loader", p.id).into_bytes();
        name.resize(24, 0);
        elf.segments.push(Segment { paddr: at, data: name });
        return Some(ProductBoard::from_image(p, elf, start, o).expect("board"));
    };
    let mut b = ProductBoard::from_transfer(p, &file, o).expect("board");
    b.elf.symbols = Elf::parse(&elf).expect("ELF").symbols;
    Some(b)
}
