//! Add the defmt linker script for this binary only (`boot-3h` does not log), mark builds that
//! carry a simulation variant or a mutant.
//!
//! Every feature named `mutant-*` or `sim-*` is a test variant that must never reach hardware.
//! The guard is derived from the prefix, so a new variant is covered without being listed;
//! `main.rs` turns the `test_variant` cfg into a compile error unless `sim` is selected.
fn main() {
    println!("cargo:rustc-link-arg-bins=-Tdefmt.x");
    println!("cargo::rustc-check-cfg=cfg(test_variant)");
    let variant = std::env::vars_os().any(|(key, _)| {
        key.to_str()
            .and_then(|k| k.strip_prefix("CARGO_FEATURE_"))
            .is_some_and(|f| f.starts_with("MUTANT_") || f.starts_with("SIM_"))
    });
    if variant {
        println!("cargo:rustc-cfg=test_variant");
    }
}
