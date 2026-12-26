//! Select the task layout by hardware and link the image for this product.
use slot_image::product::Target;
use std::{env, fs, path::PathBuf};
fn main() {
    let variants: Vec<_> = Target::ALL
        .into_iter()
        .filter(|t| env::var_os(format!("CARGO_FEATURE_{}", t.id().to_uppercase())).is_some())
        .collect();
    for model in Target::ALL {
        println!(
            "cargo:rustc-check-cfg=cfg(hardware, values(\"{}\"))",
            model.hardware().reference().id()
        );
    }
    if env::var_os("CARGO_FEATURE_BOARD").is_none() {
        return;
    }
    let [t] = variants.as_slice() else {
        panic!("choose a single product through cargo xtask build --board MODEL");
    };
    println!("cargo:rustc-link-arg-bins=-Tdefmt.x");
    let hardware = t.hardware().reference();
    println!("cargo:rustc-cfg=hardware=\"{}\"", hardware.id());
    if hardware == Target::Mb3 {
        // The 3H loader needs two vector tables and a dedicated linker script.
        return;
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    // Align the end down for the linker. The transfer may have an odd byte of padding.
    let mem = format!(
        "MEMORY {{\n FLASH : ORIGIN = {:#x}, LENGTH = {:#x}\n RAM : ORIGIN = 0x20000000, LENGTH = {:#x}\n}}\n",
        t.base(),
        t.payload_limit() & !3,
        t.ram_bytes()
    );
    fs::write(out.join("memory.x"), mem).unwrap();
    println!("cargo:rustc-link-search={}", out.display());
    println!("cargo:rustc-link-arg-bins=--undefined=PURIFIER_MODEL");
    println!("cargo:rustc-link-arg-bins=--undefined=PURIFIER_HANDS_OVER");
    println!("cargo:rustc-env=PRODUCT={}", t.id());
}
