//! Translate a resolved layout into the memory.x input shared by
//! cortex-m-rt and the SRAM-remapping startup in segments.x.
use purifier_profiles::{Target, memory::Region};
use std::fmt::Write;

fn region(script: &mut String, name: &str, span: Region) {
    writeln!(
        script,
        "  {name} : ORIGIN = {:#010x}, LENGTH = {:#x}",
        span.start, span.len
    )
    .unwrap();
}

/// The early entry and runtime use distinct vector tables only when the
/// loader calls into the application with inherited interrupts enabled.
pub fn memory_script(target: Target) -> String {
    let layout = target.memory();
    let mut script = String::from("MEMORY\n{\n");
    if layout.early.len != 0 {
        region(&mut script, "EARLY", layout.early);
    }
    region(&mut script, "FLASH", layout.runtime);
    // The M0 script names each reserved word in a NOLOAD section. Its
    // stack starts above that section. flip-link uses ordinary SRAM only.
    let ram = Region::new(layout.ram.start, layout.retained.start - layout.ram.start);
    region(&mut script, "RAM", ram);
    script.push_str("}\n");
    if layout.early.len != 0 {
        script.push_str(
            "SECTIONS { .early_vectors ORIGIN(EARLY) : { KEEP(*(.early_vectors)); } > EARLY }\n",
        );
    }
    if layout.vector_ram.len != 0 {
        for (name, value) in [
            ("APP_BASE", layout.program.start),
            ("PROGRAM_BYTES", layout.program.len),
            ("VECTOR_BYTES", layout.vector_ram.len),
            ("RADIO_RX_BYTES", layout.radio_rx.len),
            ("MOTOR_LATCH_BYTES", layout.motor_latch.len),
        ] {
            writeln!(script, "{name} = {value:#x};").unwrap();
        }
    }
    script
}
