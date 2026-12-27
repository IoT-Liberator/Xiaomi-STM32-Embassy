//! Install the board linker memory map.
use std::{env, fs, path::PathBuf};
fn main() {
    if env::var_os("CARGO_FEATURE_MB3").is_none() {
        return;
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR"));
    fs::copy("memory.x", out.join("memory.x")).expect("copy memory.x");
    println!("cargo:rustc-link-search={}", out.display());
    println!("cargo:rerun-if-changed=memory.x");
}
