//! What the scenarios need to run a purifier: its board around the firmware image, what can
//! be done to it and what can be seen of it. Every test file has this directory as its
//! module `harness` and uses the part for its boards.
//!
//! `three_h` is the 3H, `four_boards` the Elite, 4, 4 Pro and Smartmi, `any_board` one of
//! the five. `miio` is the companion on the link of each of them.
#![allow(dead_code, unused_imports)]

pub mod any_board;
pub mod deadline_timer;
pub mod four_boards;
pub mod image;
pub mod miio;
pub mod run_ends;
pub mod stock_loader;
pub mod three_h;
pub mod three_h_faults;

use cortexsim_core::cpu::Memory;
use cortexsim_core::system::System;

/// Nothing unmapped or unmodelled was touched so far.
#[track_caller]
pub fn nothing_unmodelled(sys: &System) {
    let e = sys.strict.errors.borrow();
    assert!(e.is_empty(), "unmapped/unmodelled: {:?}", &e[..e.len().min(4)]);
}

/// RAM that the firmware of this board does not use.
pub fn spare_ram(id: &str) -> u32 {
    if matches!(id, "mb3" | "meb1") { 0x2001_0000 } else { 0x2000_4000 }
}

/// An endless loop there. Its address.
pub fn endless_loop(id: &str, mem: &mut impl Memory) -> u32 {
    let at = spare_ram(id);
    mem.write32(at, 0xE7FE_E7FE);
    at
}

/// CRC-32 as the packed files have it.
pub fn crc32(data: &[u8]) -> u32 {
    data.iter().fold(0, |crc, byte| (0..8).fold(crc ^ u32::from(*byte), |c, _| c >> 1 ^ (c & 1) * 0xEDB8_8320))
}

/// A picture of sim/golden/ui: its size and its gray values.
pub fn golden(name: &str) -> ((usize, usize), Vec<u8>) {
    let path = format!("{}/../golden/ui/{name}.png", env!("CARGO_MANIFEST_DIR"));
    let data = std::fs::read(&path).unwrap_or_else(|e| panic!("golden {path}: {e}"));
    let (w, h, px) = cortexsim_purifier::devices::ssd1327::read_png_gray8(&data).expect("golden: unexpected PNG encoding");
    ((w, h), px)
}

/// 91:5 spelling: ^"\d+\.\d+\.\d+\+[0-9a-f]{8}"$
pub fn is_version(v: &str) -> bool {
    let Some(v) = v.strip_prefix('"').and_then(|v| v.strip_suffix('"')) else { return false };
    let Some((ver, build)) = v.split_once('+') else { return false };
    let parts: Vec<_> = ver.split('.').collect();
    parts.len() == 3
        && parts.iter().all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
        && build.len() == 8
        && build.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
