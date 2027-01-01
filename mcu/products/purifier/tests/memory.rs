//! Independent byte addresses from the loader and transfer observations.
//! Keep these independent of the processor and product declarations.
use purifier_profiles::Target;

#[test]
fn observed_images_and_runtime_tables_fit_their_separate_contracts() {
    // First installed vector, runtime table, maximum executable length,
    // ELF FLASH length, stack bank bytes and total maximum transfer length.
    for (id, first, runtime, capacity, flash, ram, transfer) in [
        (
            "mb3",
            0x0800_c200,
            0x0800_c400,
            212_480,
            211_968,
            262_144,
            212_992,
        ),
        (
            "meb1",
            0x0800_8000,
            0x0800_8000,
            229_376,
            229_376,
            262_144,
            229_388,
        ),
        (
            "mb5",
            0x0800_8000,
            0x0800_8000,
            227_324,
            227_324,
            49_152,
            227_330,
        ),
        (
            "vb4",
            0x0800_8000,
            0x0800_8000,
            227_324,
            227_324,
            49_152,
            227_330,
        ),
        (
            "za1",
            0x0800_2000,
            0x0800_2000,
            236_689,
            236_688,
            65_536,
            236_695,
        ),
        (
            "mb4",
            0x0800_2000,
            0x0800_2000,
            56_316,
            56_316,
            8_192,
            56_322,
        ),
        (
            "mb4a",
            0x0800_2000,
            0x0800_2000,
            56_316,
            56_316,
            8_192,
            56_322,
        ),
        (
            "rmb1",
            0x0800_2000,
            0x0800_2000,
            56_316,
            56_316,
            8_192,
            56_322,
        ),
    ] {
        let target: Target = id.parse().unwrap();
        let layout = target.memory();
        assert_eq!(layout.program.start, first, "{id}");
        assert_eq!(layout.program.len as usize, capacity, "{id}");
        assert_eq!(layout.runtime.start, runtime, "{id}");
        assert_eq!(layout.runtime.len, flash, "{id}");
        assert_eq!(layout.ram.start, 0x2000_0000, "{id}");
        assert_eq!(layout.ram.len, ram, "{id}");
        assert_eq!(target.transfer_len(capacity).unwrap(), transfer, "{id}");
        assert!(target.transfer_len(capacity + 1).is_err());
    }
}

#[test]
fn remapped_vectors_radio_and_latch_leave_a_contiguous_stack() {
    for id in ["mb4", "mb4a", "rmb1"] {
        let target: Target = id.parse().unwrap();
        let layout = target.memory();
        assert_eq!(layout.vector_ram.start, 0x2000_0000);
        assert_eq!(layout.vector_ram.len, 192);
        assert_eq!(layout.radio_rx.start, 0x2000_00c0);
        assert_eq!(layout.radio_rx.len, 32);
        assert_eq!(layout.motor_latch.start, 0x2000_00e0);
        assert_eq!(layout.motor_latch.len, 4);
        assert_eq!(layout.stack_bank.start, 0x2000_00e4);
        assert_eq!(layout.stack_bank.end(), 0x2000_2000);
        assert!(target.loader().staging().is_none());
        assert!(target.loader().mark().is_none());
    }
}

#[test]
fn reserved_history_and_called_startup_are_independent() {
    use purifier_profiles::{
        boot::{APPLICATION_RECEIVER, XIAOMI_NATIVE_SLOT},
        memory::{MemoryLayout, Retention},
    };

    let target: Target = "mb3".parse().unwrap();
    let board = target.product().board;
    let reservations = board.reservations;
    for loader in [&XIAOMI_NATIVE_SLOT, &APPLICATION_RECEIVER] {
        let resolve = |retention| {
            MemoryLayout::resolve(
                board.processor,
                loader,
                reservations.with_retention(retention),
            )
        };
        let sram = resolve(Retention::StartupSram);
        let backup = resolve(Retention::BackupRegisters);
        assert_eq!(sram.application, backup.application);
        assert_eq!(sram.program, backup.program);
        assert_eq!(sram.runtime, backup.runtime);
        assert_eq!(sram.early, backup.early);
        assert_eq!(sram.ram, backup.ram);
        assert_eq!(sram.retained.start, 0x2003_fff0);
        assert_eq!(sram.retained.len, 16);
        assert_eq!(sram.stack_bank.end(), 0x2003_fff0);
        if loader == &XIAOMI_NATIVE_SLOT {
            assert_eq!(backup, sram);
            assert_eq!(sram.early.len, 512);
        } else {
            assert_eq!(backup.retained.len, 0);
            assert_eq!(backup.stack_bank.end(), 0x2004_0000);
            assert_eq!(sram.early.len, 0);
        }
    }
}

#[test]
#[should_panic(expected = "this processor has no supported backup-register history adapter")]
fn unsupported_backup_bank_is_rejected() {
    use purifier_profiles::memory::{MemoryLayout, Retention};

    let target: Target = "mb4".parse().unwrap();
    MemoryLayout::resolve(
        target.processor(),
        target.loader(),
        target
            .product()
            .board
            .reservations
            .with_retention(Retention::BackupRegisters),
    );
}

#[test]
#[should_panic(expected = "loader region outside processor flash")]
fn incompatible_flash_size_cannot_swallow_the_staging_slot() {
    use processors::gd32f30x::GD32F30X_RC;
    use purifier_profiles::{
        boot::XIAOMI_NATIVE_SLOT,
        memory::{MemoryLayout, Reservations},
    };
    // The primary slot fits in 256 KiB, but staging would overrun the bank.
    MemoryLayout::resolve(&GD32F30X_RC, &XIAOMI_NATIVE_SLOT, Reservations::NONE);
}

#[test]
#[should_panic(expected = "overlapping loader regions")]
fn increasing_the_program_extent_cannot_cover_the_update_mark() {
    use purifier_profiles::memory::MemoryLayout;
    let target: Target = "vb4".parse().unwrap();
    let mut loader = *target.loader();
    loader.application.start -= 0x800;
    MemoryLayout::resolve(
        target.processor(),
        &loader,
        target.product().board.reservations,
    );
}

#[test]
#[should_panic(expected = "misaligned application vectors")]
fn misaligned_application_vectors_are_rejected_before_linking() {
    use purifier_profiles::memory::MemoryLayout;
    let target: Target = "rmb1".parse().unwrap();
    let mut loader = *target.loader();
    loader.application.start += 4;
    MemoryLayout::resolve(
        target.processor(),
        &loader,
        target.product().board.reservations,
    );
}

#[test]
fn mark_pages_and_staging_do_not_follow_the_display_controller() {
    for (id, mark, size, staging) in [
        ("mb3", 0x0800_8000, 0x4000, Some(0x0804_0000)),
        ("meb1", 0x0800_4000, 0x4000, Some(0x0804_0000)),
        ("mb5", 0x0800_7800, 0x800, None),
        ("vb4", 0x0800_7800, 0x800, None),
        ("za1", 0x0807_f800, 0x800, None),
    ] {
        let target: Target = id.parse().unwrap();
        let loader = target.loader();
        let page = loader.mark().unwrap();
        assert_eq!((page.start, page.len), (mark, size), "{id}");
        assert_eq!(loader.staging().map(|area| area.start), staging, "{id}");
        assert!(!loader.application.overlaps(page));
        if let Some(area) = loader.staging() {
            assert_eq!(area.len, 256 * 1024);
            assert!(target.transfer_len(target.payload_limit()).unwrap() <= area.len as usize);
        }
    }
}

const BANKS: &[processors::memory::Bank] = {
    use processors::memory::{Bank, Region};
    &[
        Bank::Sram(Region::new(0x2000_8000, 0x2000)),
        Bank::Flash(Region::new(0x0800_0000, 0x80000)),
        Bank::Sram(Region::new(0x2000_0000, 0x2000)),
    ]
};

#[test]
fn startup_selects_the_named_bank_without_changing_the_image() {
    use purifier_profiles::memory::MemoryLayout;
    let target: Target = "mb3".parse().unwrap();
    let board = target.product().board;
    let primary = processors::Processor {
        memory: BANKS,
        startup_sram_base: 0x2000_0000,
        ..*board.processor
    };
    let secondary = processors::Processor {
        startup_sram_base: 0x2000_8000,
        ..primary
    };
    let first = MemoryLayout::resolve(&primary, target.loader(), board.reservations);
    let second = MemoryLayout::resolve(&secondary, target.loader(), board.reservations);
    assert_eq!(first.stack_bank.start, 0x2000_0000);
    assert_eq!(first.retained.start, 0x2000_1ff0);
    assert_eq!(second.stack_bank.start, 0x2000_8000);
    assert_eq!(second.retained.start, 0x2000_9ff0);
    assert_eq!(first.application, second.application);
    assert_eq!(first.program, second.program);
    assert_eq!(first.early, second.early);
    assert_eq!(first.runtime, second.runtime);
}

#[test]
#[should_panic(expected = "startup SRAM base does not name a bank")]
fn a_gap_between_sram_banks_cannot_host_startup() {
    use purifier_profiles::memory::MemoryLayout;
    let target: Target = "mb3".parse().unwrap();
    let board = target.product().board;
    let cpu = processors::Processor {
        memory: BANKS,
        startup_sram_base: 0x2000_4000,
        ..*board.processor
    };
    MemoryLayout::resolve(&cpu, target.loader(), board.reservations);
}

#[test]
#[should_panic(expected = "startup SRAM must begin at the remapped vectors")]
fn sram_remap_enforces_the_processor_alias() {
    use purifier_profiles::memory::MemoryLayout;
    let target: Target = "mb4".parse().unwrap();
    let board = target.product().board;
    let cpu = processors::Processor {
        memory: BANKS,
        startup_sram_base: 0x2000_8000,
        ..*board.processor
    };
    MemoryLayout::resolve(&cpu, target.loader(), board.reservations);
}

#[test]
fn radio_and_motor_reserve_only_the_storage_they_own() {
    use purifier_profiles::memory::{MemoryLayout, Reservations};
    let target: Target = "mb4".parse().unwrap();
    let resolve =
        |reservations| MemoryLayout::resolve(target.processor(), target.loader(), reservations);
    let baseline = resolve(Reservations::NONE);
    let radio = resolve(Reservations::NONE.with_radio_dma());
    let motor = resolve(Reservations::NONE.with_motor_latch());
    let combined = resolve(Reservations::NONE.with_radio_dma().with_motor_latch());
    assert_eq!(combined, target.memory());
    for layout in [radio, motor, combined] {
        assert_eq!(layout.vector_ram, baseline.vector_ram);
        assert_eq!(layout.program, baseline.program);
        assert_eq!(layout.retained, baseline.retained);
    }
    assert_eq!((radio.radio_rx.len, radio.motor_latch.len), (32, 0));
    assert_eq!((motor.radio_rx.len, motor.motor_latch.len), (0, 4));
    assert_eq!(baseline.stack_bank.len - combined.stack_bank.len, 36);
}

#[test]
fn the_same_radio_reservation_can_use_another_sram_bank() {
    use processors::memory::Region;
    use purifier_profiles::memory::{MemoryLayout, Reservations};
    let target: Target = "mb4".parse().unwrap();
    let cpu = processors::Processor {
        memory: BANKS,
        ..*target.processor()
    };
    let motor = Reservations::NONE.with_motor_latch();
    let without_radio = MemoryLayout::resolve(&cpu, target.loader(), motor);
    let primary = MemoryLayout::resolve(&cpu, target.loader(), motor.with_radio_dma());
    let secondary =
        MemoryLayout::resolve(&cpu, target.loader(), motor.with_radio_dma_in(0x2000_8000));
    assert_eq!(secondary.radio_rx, Region::new(0x2000_8000, 32));
    assert_eq!(primary.radio_rx, Region::new(0x2000_00c0, 32));
    assert_eq!(
        secondary,
        MemoryLayout {
            radio_rx: secondary.radio_rx,
            ..without_radio
        }
    );
}

#[test]
#[should_panic(expected = "SRAM base does not name a bank")]
fn a_radio_bank_must_be_present_in_the_processor_map() {
    use purifier_profiles::memory::{MemoryLayout, Reservations};
    let target: Target = "mb4".parse().unwrap();
    MemoryLayout::resolve(
        target.processor(),
        target.loader(),
        Reservations::NONE.with_radio_dma_in(0x2000_8000),
    );
}

#[test]
fn separate_flash_banks_can_hold_distinct_loader_regions() {
    use processors::memory::{Bank, Region};
    use purifier_profiles::memory::MemoryLayout;
    let target: Target = "mb3".parse().unwrap();
    const BANKS: &[Bank] = &[
        Bank::Flash(Region::new(0x0800_0000, 0x40000)),
        Bank::Flash(Region::new(0x0804_0000, 0x40000)),
        Bank::Sram(Region::new(0x2000_0000, 0x40000)),
    ];
    let cpu = processors::Processor {
        memory: BANKS,
        ..*target.processor()
    };
    assert_eq!(
        MemoryLayout::resolve(&cpu, target.loader(), target.product().board.reservations),
        target.memory(),
    );
}

#[test]
#[should_panic(expected = "loader region outside processor flash")]
fn a_flat_image_cannot_bridge_adjacent_banks() {
    use processors::memory::{Bank, Region};
    use purifier_profiles::memory::MemoryLayout;
    let target: Target = "mb3".parse().unwrap();
    const BANKS: &[Bank] = &[
        Bank::Flash(Region::new(0x0800_0000, 0x20000)),
        Bank::Flash(Region::new(0x0802_0000, 0x20000)),
        Bank::Flash(Region::new(0x0804_0000, 0x40000)),
        Bank::Sram(Region::new(0x2000_0000, 0x40000)),
    ];
    let cpu = processors::Processor {
        memory: BANKS,
        ..*target.processor()
    };
    MemoryLayout::resolve(&cpu, target.loader(), target.product().board.reservations);
}
