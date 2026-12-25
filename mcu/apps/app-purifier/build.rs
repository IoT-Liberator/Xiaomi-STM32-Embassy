//! The memory map: the Elite's, or the one that 4, 4 Pro and Smartmi share.
use slot_image::product::{SHARED_BASE, TAG, Target};
use std::{env, fs, path::PathBuf};
fn main() {
    let on = |name: &str| env::var_os(format!("CARGO_FEATURE_{name}")).is_some();
    if !on("BOARD") {
        return;
    }
    let (id, base, len, ram) = match (on("MEB1"), on("GD32")) {
        (true, false) => {
            let t = Target::Meb1;
            (
                t.id(),
                t.base(),
                t.payload_limit() as u32 & !3,
                t.ram_bytes(),
            )
        }
        // RAM of the smallest of the three.
        (false, true) => (
            "gd32",
            SHARED_BASE,
            TAG - SHARED_BASE,
            Target::Vb4.ram_bytes(),
        ),
        _ => panic!("choose a board through cargo xtask build --board MODEL"),
    };
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let mem = format!(
        "MEMORY {{\n FLASH : ORIGIN = {base:#x}, LENGTH = {len:#x}\n RAM : ORIGIN = 0x20000000, LENGTH = {ram:#x}\n}}\n"
    );
    fs::write(out.join("memory.x"), mem).unwrap();
    println!("cargo:rustc-link-search={}", out.display());
    println!("cargo:rustc-link-arg-bins=-Tdefmt.x");
    println!("cargo:rustc-link-arg-bins=--undefined=PURIFIER_MODEL");
    println!("cargo:rustc-link-arg-bins=--undefined=PURIFIER_HANDS_OVER");
    println!("cargo:rustc-env=PRODUCT={id}");
}
