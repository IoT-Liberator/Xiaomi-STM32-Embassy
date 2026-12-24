//! Generate only the memory map for the selected simulator target.
use slot_image::product::Target;
use std::{env, fs, path::PathBuf};
fn main() {
    let variants: Vec<_> = [Target::Meb1, Target::Mb5, Target::Vb4, Target::Za1]
        .into_iter()
        .filter(|t| env::var_os(format!("CARGO_FEATURE_{}", t.id().to_uppercase())).is_some())
        .collect();
    if env::var_os("CARGO_FEATURE_SIM").is_none() {
        return;
    }
    let [t] = variants.as_slice() else {
        panic!("choose a single product through cargo xtask build --board MODEL");
    };
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    // Align the end down for the linker. The transfer may have an odd byte of padding.
    let mem = format!(
        "MEMORY {{\n FLASH : ORIGIN = {:#x}, LENGTH = {:#x}\n RAM : ORIGIN = 0x20000000, LENGTH = {:#x}\n}}\n",
        t.base(),
        t.payload_limit() & !3,
        // The 4 Pro keeps the reset flags of its start in the last 16 bytes.
        t.ram_bytes() - if *t == Target::Vb4 { 16 } else { 0 }
    );
    fs::write(out.join("memory.x"), mem).unwrap();
    println!("cargo:rustc-link-search={}", out.display());
    println!("cargo:rustc-link-arg-bins=-Tdefmt.x");
    println!("cargo:rustc-link-arg-bins=--undefined=PURIFIER_MODEL");
    if env::var_os("CARGO_FEATURE_STOCK_LOADER").is_some() {
        println!("cargo:rustc-link-arg-bins=--undefined=PURIFIER_HANDS_OVER");
    }
    println!("cargo:rustc-env=PRODUCT={}", t.id());
}
