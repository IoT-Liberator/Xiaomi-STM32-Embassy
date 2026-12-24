//! Add the defmt linker script for this binary only: `boot-3h` does not log.
fn main() {
    println!("cargo:rustc-link-arg-bins=-Tdefmt.x");
}
