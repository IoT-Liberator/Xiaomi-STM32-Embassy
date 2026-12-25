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
        // The part that every board has. The others are in uni.x.
        (true, false) if on("UNI") => ("uni", F412_BASE, TAG_GD32, Target::Vb4),
        (true, false) => ("f412", F412_BASE, TAG_F412, Target::Mb5a),
        (false, true) => ("gd32", SHARED_BASE, TAG_GD32, Target::Vb4),
        _ => panic!("choose a board through cargo xtask build --board MODEL"),
    };
    let (len, ram) = (end - base, small.ram_bytes());
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let mem = format!(
        "MEMORY {{\n FLASH : ORIGIN = {base:#x}, LENGTH = {len:#x}\n RAM : ORIGIN = 0x20000000, LENGTH = {ram:#x}\n}}\n"
    );
    let parts = if id == "uni" {
        include_str!("uni.x")
    } else {
        ""
    };
    fs::write(out.join("memory.x"), mem + parts).unwrap();
    if id == "uni" {
        // The tables of the two families are not the linker's business.
        fs::write(out.join("device.x"), "").unwrap();
        // Boards of different kinds use the same addresses for different things.
        println!("cargo:rustc-link-arg-bins=--no-check-sections");
    }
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
