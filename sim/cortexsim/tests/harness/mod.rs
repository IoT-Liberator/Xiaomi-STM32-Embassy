//! One simulation for each packed product. image.rs loads the file and ELF,
//! sim.rs runs virtual time and checks accesses, and unit.rs selects the
//! hardware for cases shared by several targets. Expected wiring and values
//! come from profile.rs, independent of the application.
//!
//! Shared tests use Unit and the same MIIO peer. Hardware probes can
//! inspect the assembled peripherals directly. I²C devices receive only
//! the cycle, time and signal operations exposed by CortexSim's Context.
#![allow(dead_code, unused_imports)]

pub mod deadline_timer;
pub mod faults;
pub mod gas;
pub mod handoff;
pub mod image;
pub mod log;
pub mod miio;
pub mod panel;
pub mod peripherals;
pub mod profile;
pub mod run_ends;
pub mod sim;
pub mod unit;

use cortexsim_core::cpu::Memory;
use cortexsim_core::system::System;

/// Nothing unmapped or unmodelled was touched so far.
#[track_caller]
pub fn nothing_unmodelled(sys: &System) {
    let e = sys.strict.errors.borrow();
    assert!(
        e.is_empty(),
        "unmapped/unmodelled: {:?}",
        &e[..e.len().min(4)]
    );
}

/// Test scratch near the bottom of OLED SRAM, far below the live descending
/// stack. In particular, 0x2000_4000 is inside ordinary stack usage on mb5/vb4.
pub const SPARE_RAM: u32 = 0x2000_0100;

/// An endless loop there. Its address.
pub fn endless_loop(mem: &mut impl Memory) -> u32 {
    mem.write32(SPARE_RAM, 0xE7FE_E7FE);
    SPARE_RAM
}

pub use firmware_scenarios::crc32;

/// A picture of sim/golden/ui: its size and its gray values.
pub fn golden(name: &str) -> ((usize, usize), Vec<u8>) {
    let path = format!("{}/../golden/ui/{name}.png", env!("CARGO_MANIFEST_DIR"));
    let data = std::fs::read(&path).unwrap_or_else(|e| panic!("golden {path}: {e}"));
    let (w, h, px) =
        cortexsim_host::png::read_png_gray8(&data).expect("golden: unexpected PNG encoding");
    ((w, h), px)
}

/// 91:5 spelling: ^"\d+\.\d+\.\d+\+[0-9a-f]{8}"$
pub fn is_version(v: &str) -> bool {
    let Some(v) = v.strip_prefix('"').and_then(|v| v.strip_suffix('"')) else {
        return false;
    };
    let Some((ver, build)) = v.split_once('+') else {
        return false;
    };
    let parts: Vec<_> = ver.split('.').collect();
    parts.len() == 3
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
        && build.len() == 8
        && build
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Register one implementation for each hardware profile that can exercise it.
/// xtask selects the resulting hardware module, including for a new product
/// that reuses the same electronics.
#[macro_export]
macro_rules! scenarios {
    ([$($board:ident),+] $cases:tt) => {
        $(mod $board {
            $crate::scenarios!(@run $board $cases);
        })+
    };
    (@run $board:ident { $($subject:ident::$case:ident,)+ }) => {
        $(#[test]
        fn $case() {
            assert_eq!($crate::harness::image::reference_board_id(), stringify!($board), "a scenario of another board");
            $crate::$subject::$case();
        })+
    };
}
