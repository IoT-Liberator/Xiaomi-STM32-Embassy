//! One linker script per image: the bootloader in sectors 0-1, the application in the primary slot.
fn main() {
    let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    for (bin, script) in [("boot-standin", "boot.x"), ("stock-app-standin", "app.x")] {
        println!("cargo:rustc-link-arg-bin={bin}=-T{dir}/{script}");
        println!("cargo:rustc-link-arg-bin={bin}=--nmagic");
        println!("cargo:rerun-if-changed={script}");
    }
    println!("cargo:rerun-if-changed=common.x");
    println!("cargo:rustc-link-search={dir}");
}
