// Link only the CortexSim reset vectors and SRAM marker layout in this directory.
fn main() {
    println!("cargo:rerun-if-changed=sim.x");
    println!(
        "cargo:rustc-link-arg=-T{}/sim.x",
        env!("CARGO_MANIFEST_DIR")
    );
    println!("cargo:rustc-link-arg=--nmagic");
}
