//! Add the defmt linker script.
fn main() {
    println!("cargo:rustc-link-arg-bins=-Tdefmt.x");
}
