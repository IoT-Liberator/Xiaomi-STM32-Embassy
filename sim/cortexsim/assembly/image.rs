// Adapted from IoT-Liberator/CortexSim 72932f29. See CortexSim-LICENSE and CortexSim-NOTICE.
//! Validate memory placement before building the virtual appliance.
use super::*;

pub(super) fn load(p: &Product, elf: &Elf, opts: &ProductOptions) -> Result<Mcu, String> {
    let chip = p.chip;
    let mut mcu = Mcu::new(chip);
    // The vector table a boot loader leaves at the start of the flash:
    // a null pointer reads it through the boot alias. Made up here (a
    // stack in the RAM, a reset handler that loops).
    // Not where the image has something of its own there.
    if opts.boot_alias && elf.segments.iter().all(|s| s.paddr >= p.load) {
        for (o, v) in [
            (0, chip.ram_base + 0x1000),
            (4, chip.flash_base + 0x101),
            (0x100, 0xE7FE_E7FE),
        ] {
            mcu.load(&v.to_le_bytes(), chip.flash_base + o);
        }
    }
    for s in &elf.segments {
        let within = |base: u32, size: u32| {
            s.paddr.wrapping_sub(base) as usize + s.data.len() <= size as usize
        };
        if !within(chip.flash_base, chip.flash_size) && !within(chip.ram_base, chip.ram_size) {
            return Err(format!(
                "{:#010x}+{:#x} is outside the flash and the RAM of the {}",
                s.paddr,
                s.data.len(),
                chip.name
            ));
        }
        mcu.load(&s.data, s.paddr);
    }
    let sys = mcu.sys.clone();
    let hub = &sys.p.f4;
    hub.hse_hz.set(p.hse_hz);
    if opts.instant_log_uart {
        hub.uart_instant_tx.set(1 << 2);
    }

    Ok(mcu)
}
