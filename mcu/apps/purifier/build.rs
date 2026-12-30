//! Resolve a product feature from `Target::all()` to its linker map.
//! `PRODUCT` is the exact selector for the application and image markers.
//! The OLED adapter in `src/model.rs` resolves that selector at compile time.
//! Entry ABI, transfer format and update receiver use independent selections.
#[path = "../../boards/purifier-boards/build/boot.rs"]
mod boot;
use purifier_models::{Model, Target};
use std::{env, fs, path::PathBuf};
fn main() {
    let selected_targets: Vec<_> = Target::all()
        .filter(|t| env::var_os(format!("CARGO_FEATURE_{}", t.id().to_uppercase())).is_some())
        .collect();
    boot::select(
        selected_targets
            .first()
            .and_then(|t| t.oled_hardware())
            .map(|hw| hw.boot()),
    );
    for model in Model::ALL {
        println!(
            "cargo:rustc-check-cfg=cfg(hardware, values(\"{}\"))",
            model.hardware().reference().id()
        );
    }
    if env::var_os("CARGO_FEATURE_FIRMWARE").is_none() {
        return;
    }
    let [t] = selected_targets.as_slice() else {
        panic!("choose a single product through cargo xtask build --board MODEL");
    };
    println!("cargo:rustc-env=PRODUCT={}", t.id());
    let Some(hardware) = t.oled_hardware() else {
        let map = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap()).join("segments.x");
        println!("cargo:rerun-if-changed={}", map.display());
        println!("cargo:rustc-link-arg-bins=-T{}", map.display());
        println!("cargo:rustc-link-arg-bins=--nmagic");
        println!("cargo:rustc-link-arg-bins=--defsym=APP_BASE={}", t.base());
        println!(
            "cargo:rustc-link-arg-bins=--defsym=PROGRAM_BYTES={}",
            t.payload_limit()
        );
        println!(
            "cargo:rustc-link-arg-bins=--defsym=RAM_BYTES={}",
            t.ram_bytes()
        );
        println!("cargo:rustc-link-arg-bins=--undefined=PURIFIER_MODEL");
        return;
    };
    println!("cargo:rustc-link-arg-bins=-Tdefmt.x");
    println!("cargo:rustc-cfg=hardware=\"{}\"", hardware.reference().id());
    if hardware.boot().transfer != purifier_models::boot::Transfer::Slot {
        // Transfer ELFs require the exact selector even when their envelopes overlap.
        println!("cargo:rustc-link-arg-bins=--undefined=PURIFIER_MODEL");
        println!("cargo:rustc-link-arg-bins=--undefined=PURIFIER_HANDS_OVER");
    }
    if hardware.boot().entry == purifier_models::boot::Entry::Call {
        // The 3H loader needs two vector tables. See boards/purifier-boards/memory.x.
        return;
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    // Redirect both the packed vector and ELF entry through the first
    // instruction in reset_entry.rs, before set-sp and set-vtor.
    println!("cargo:rustc-link-arg-bins=--wrap=Reset");
    println!("cargo:rustc-link-arg-bins=--entry=__wrap_Reset");
    // Align the end down for the linker. The transfer may have an odd byte of padding.
    let mem = format!(
        "MEMORY {{\n FLASH : ORIGIN = {:#x}, LENGTH = {:#x}\n RAM : ORIGIN = 0x20000000, LENGTH = {:#x}\n}}\n",
        t.base(),
        t.payload_limit() & !3,
        t.ram_bytes()
    );
    fs::write(out.join("memory.x"), mem).unwrap();
    println!("cargo:rustc-link-search={}", out.display());
}
