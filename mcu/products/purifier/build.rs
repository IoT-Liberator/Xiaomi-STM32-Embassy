//! Filter the catalogue before parsing firmware modules.
mod selection;
fn main() {
    if selection::select().is_some() {
        // Only this crate compiles the selected schematic. The product
        // references its board symbol directly, so a wrong selection also
        // fails to compile even when both boards use the same processor.
        let wiring = std::env::vars_os()
            .filter(|(key, _)| key.to_string_lossy().starts_with("CARGO_FEATURE_WIRING_"))
            .count();
        assert_eq!(wiring, 1, "select exactly one board through cargo xtask");
    }
}
