//! Exercise the inputs and the target model before interpreting a loader trace.
use super::{decision, image::*, interruption, machine::*, transfer};
use cortexsim_core::{
    chip::STM32F412RE,
    cpu::Memory,
    mcu::{Mcu, Stop},
};

#[test]
fn shared_cases_run_on_both_loaders() {
    // Both sets of functions are generated from these declarations. A test
    // specific to one image must not be used to replace a shared case.
    let mut names = std::collections::BTreeSet::new();
    for &name in decision::SHARED
        .iter()
        .chain(transfer::SHARED)
        .chain(interruption::SHARED)
        .chain(super::observation::SHARED)
    {
        assert!(names.insert(name), "duplicate shared case {name}");
    }
    assert_eq!(names.len(), 75);
}
#[test]
fn capture_selection() {
    let directory = std::env::temp_dir().join(format!("purifier-loader-{}", std::process::id()));
    let file = directory.join("analysis/v21-rollback/current-flash-read1.bin");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let select = |key: &str, value: &std::path::Path| {
        capture_path(|k| (k == key).then(|| value.to_owned()), &directory)
    };
    assert_eq!(
        select("AP3H_EVIDENCE_SEARCH", std::path::Path::new("0")),
        Ok(None)
    );
    assert!(select("AP3H_EVIDENCE_DIR", &directory).is_err());
    std::fs::write(&file, b"example").unwrap();
    assert_eq!(
        select("AP3H_EVIDENCE_DIR", &directory),
        Ok(Some(file.clone()))
    );
    assert_eq!(select("AP3H_STOCK_FLASH", &file), Ok(Some(file)));
    std::fs::remove_dir_all(directory).unwrap();
}
#[test]
fn slot_header() {
    let slot = app(42, 0x1001);
    assert_eq!(word(&slot, 0), crc(&slot[8..]));
    assert_eq!(word(&slot, 4) as usize, slot.len());
    assert_eq!(word(&slot, 0x204), ENTRY | 1);
    assert_eq!(flash(&[0; 0x8000], 0, &slot, &slot).len(), SIZE);
}
#[test]
fn bitwise_crc_agrees_with_packer() {
    assert_eq!(crc(b"123456789"), slot_image::crc(b"123456789"));
}
#[test]
fn flash_needs_unlock_and_only_erasure_restores_ones() {
    let mut m = Mcu::new(&STM32F412RE);
    let at = FLAG;
    m.mem.write8(at, 0);
    assert_eq!(m.mem.read8(at), 255);
    assert_ne!(m.mem.read32(FLASH + 12) & (1 << 7), 0);
    m.mem.write32(FLASH + 4, 0x4567_0123);
    m.mem.write32(FLASH + 4, 0xcdef_89ab);
    m.mem.write32(FLASH + 12, 1 << 7);
    m.mem.write32(FLASH + 16, 1);
    m.stand_still(true);
    for b in [0x55, 0xff] {
        m.mem.write8(at, b);
        assert_eq!(m.mem.read8(at), 0x55);
        let _ = m.run_until(m.now() + 16_000, &mut |_, _| Ok(None));
    }
    assert_eq!(m.sys.p.f4.flash_programmed.get(), 2);
    m.mem.write32(FLASH + 16, 2 | (2 << 3) | (1 << 16));
    assert_eq!(
        m.run_until(m.now() + 16_000_000, &mut |_, _| Ok(None)),
        Stop::Reached
    );
    assert_eq!(m.mem.read8(at), 255);
}
#[test]
fn retention_depends_on_reset_kind() {
    let mut m = Machine::new(standin(), 0, &[], &[], super::host::Host::silent());
    m.fill = 0xa5;
    m.mcu.mem.ram.fill(m.fill);
    m.mcu.mem.write16(RAM, 0x3412);
    m.mcu.mem.write16(RAM + 0x3fffe, 0x7856);
    let before = m.mcu.mem.ram.clone();
    m.reboot(true);
    assert!(m.mcu.mem.ram == before);
    m.reboot(false);
    assert_eq!(m.mcu.mem.ram.len(), 0x40000);
    assert!(m.mcu.mem.ram.iter().all(|&b| b == m.fill));
}
