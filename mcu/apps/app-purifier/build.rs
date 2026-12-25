//! The memory map: one for the boards with an STM32F412, one for those with a GD32.
use slot_image::product::{F412_BASE, SHARED_BASE, TAG_F412, TAG_GD32, Target};
use std::{env, fs, path::PathBuf};
fn main() {
    let on = |name: &str| env::var_os(format!("CARGO_FEATURE_{name}")).is_some();
    if !on("BOARD") {
        return;
    }
    // RAM of the smallest board of each.
    let (id, base, end, small) = match (on("F412") | on("UNI"), on("GD32")) {
        // Measured first, placed afterwards.
        (true, false) if on("UNI") => ("uni", F412_BASE, 0x0808_0000, Target::Vb4),
        (true, false) => ("f412", F412_BASE, TAG_F412, Target::Mb5a),
        (false, true) => ("gd32", SHARED_BASE, TAG_GD32, Target::Vb4),
        _ => panic!("choose a board through cargo xtask build --board MODEL"),
    };
    let (len, ram) = (end - base, small.ram_bytes());
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let mem = format!(
        "MEMORY {{\n FLASH : ORIGIN = {base:#x}, LENGTH = {len:#x}\n RAM : ORIGIN = 0x20000000, LENGTH = {ram:#x}\n}}\n"
    );
    fs::write(out.join("memory.x"), mem).unwrap();
    println!("cargo:rustc-link-search={}", out.display());
    println!("cargo:rustc-link-arg-bins=-Tdefmt.x");
    if id != "gd32" {
        for entry in ["__early_reset", "__early_mask"] {
            println!("cargo:rustc-link-arg-bins=--undefined={entry}");
        }
    }
    println!("cargo:rustc-link-arg-bins=--undefined=PURIFIER_MODEL");
    println!("cargo:rustc-link-arg-bins=--undefined=PURIFIER_HANDS_OVER");
    println!("cargo:rustc-env=PRODUCT={id}");
}
