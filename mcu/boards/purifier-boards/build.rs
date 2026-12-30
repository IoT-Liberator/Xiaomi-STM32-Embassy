//! Bind Cargo's pin map to the boot and peripheral contracts.
#[path = "build/boot.rs"]
mod boot;
use purifier_models::{
    Hardware, Model,
    boot::{Entry, Retention},
};
use std::{env, fs, path::PathBuf};
fn main() {
    // Products can share a board feature, named by its reference design.
    let hardware = Model::ALL.into_iter().map(Model::hardware).find(|hw| {
        let id = hw.reference().id().to_ascii_uppercase();
        env::var_os(format!("CARGO_FEATURE_{id}")).is_some()
    });
    boot::select(hardware.map(Hardware::boot));
    println!("cargo:rustc-check-cfg=cfg(backup_registers)");
    println!("cargo:rustc-check-cfg=cfg(stm32f4)");
    let Some(hardware) = hardware else { return };
    if hardware.boot().retention == Retention::Backup {
        println!("cargo:rustc-cfg=backup_registers");
    }
    if matches!(hardware, Hardware::Mb3 | Hardware::Meb1) {
        println!("cargo:rustc-cfg=stm32f4");
    }
    if hardware.boot().entry == Entry::Call {
        let out = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR"));
        fs::copy("memory.x", out.join("memory.x")).expect("copy memory.x");
        println!("cargo:rustc-link-search={}", out.display());
        println!("cargo:rerun-if-changed=memory.x");
    }
}
