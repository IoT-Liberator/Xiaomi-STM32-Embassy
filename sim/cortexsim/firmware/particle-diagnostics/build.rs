// The probe has no transfer format or entry in the application registry.
fn main() {
    let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    println!("cargo:rustc-link-arg=-T{dir}/probe.x");
    println!("cargo:rustc-link-arg=--nmagic");
    println!("cargo:rerun-if-changed={dir}/probe.x");
}
