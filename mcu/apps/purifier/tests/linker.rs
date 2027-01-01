//! Exercise the actual build script's memory.x renderer.
#[path = "../build/linker.rs"]
mod linker;
use purifier_profiles::Target;

#[test]
fn generated_regions_agree_with_the_startup_contracts() {
    for (id, flash, len, ram) in [
        ("mb3", 0x0800_c400, 211_968, 262_128),
        ("meb1", 0x0800_8000, 229_376, 262_144),
        ("mb5", 0x0800_8000, 227_324, 49_152),
        ("vb4", 0x0800_8000, 227_324, 49_152),
        ("za1", 0x0800_2000, 236_688, 65_536),
        ("mb4", 0x0800_2000, 56_316, 8_192),
        ("mb4a", 0x0800_2000, 56_316, 8_192),
        ("rmb1", 0x0800_2000, 56_316, 8_192),
    ] {
        let target: Target = id.parse().unwrap();
        let script = linker::memory_script(target);
        assert!(
            script.contains(&format!(
                "FLASH : ORIGIN = {flash:#010x}, LENGTH = {len:#x}"
            )),
            "{id}"
        );
        assert!(
            script.contains(&format!("RAM : ORIGIN = 0x20000000, LENGTH = {ram:#x}")),
            "{id}"
        );
        assert_eq!(
            script.contains("EARLY : ORIGIN = 0x0800c200, LENGTH = 0x200"),
            id == "mb3"
        );
        assert_eq!(script.contains(".early_vectors"), id == "mb3");
        if matches!(id, "mb4" | "mb4a" | "rmb1") {
            assert!(script.contains("VECTOR_BYTES = 0xc0;"));
            assert!(script.contains("RADIO_RX_BYTES = 0x20;"));
            assert!(script.contains("MOTOR_LATCH_BYTES = 0x4;"));
        }
    }
}
