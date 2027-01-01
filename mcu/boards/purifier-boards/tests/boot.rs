//! Exercise the same build selectors that compile the application and board.
#[path = "../build/retention.rs"]
mod retention;
#[path = "../build/boot.rs"]
pub mod startup;

use purifier_profiles::{
    BufferedModel, Hardware, Model, Product, Target,
    boot::{Boot, ColdHistory},
    catalogue::Protocol,
    memory::Retention,
};

#[test]
fn changing_the_history_supply_never_selects_another_entry_receiver_or_crc_source() {
    for model in BufferedModel::all() {
        let expected: &[&str] = match model.hardware() {
            Hardware::AcM6B01 => &[
                r#"loader_entry="call""#,
                r#"update_receiver="slot_flag""#,
                "slot_image",
            ],
            Hardware::Meb1Board => &[
                r#"loader_entry="reset""#,
                r#"update_receiver="application""#,
            ],
            Hardware::Mb5Board | Hardware::AcM15ScB01 | Hardware::Za1Board => {
                &[r#"loader_entry="reset""#, r#"update_receiver="page_mark""#]
            }
        };
        let design = Target::Buffered(model).boot().unwrap();
        for history in [ColdHistory::Lost, ColdHistory::Retained] {
            let boot = Boot { history, ..design };
            assert_eq!(
                boot.recovery(1 << 27).keep_history,
                history == ColdHistory::Retained
            );
            assert_eq!(startup::bindings(boot).collect::<Vec<_>>(), expected);
            assert_eq!(
                boot.transfer.program_len(1234, model.payload_limit()),
                model.program_len(1234)
            );
            for flags in 0..64 {
                assert_eq!(
                    boot.reset_cause(flags << 25),
                    design.reset_cause(flags << 25)
                );
            }
        }
    }
}

#[test]
fn the_same_assembly_can_select_another_products_image_contract() {
    let source = Model::Mb3.expect_buffered().product();
    let candidate = Product {
        loader: Model::Meb1.expect_buffered().product().loader,
        protocol: match source.protocol {
            Protocol::Properties(profile) => Protocol::Properties(profile),
            Protocol::Numeric(profile) => Protocol::Numeric(profile),
        },
        ..*source
    };
    let original = Target::Buffered(Model::Mb3.expect_buffered())
        .boot()
        .unwrap();
    let selected = Boot::for_product(&candidate).unwrap();

    assert!(std::ptr::eq(candidate.board, source.board));
    assert_eq!(selected.history, original.history);
    assert_eq!(
        retention::binding(candidate.board.reservations.retention()),
        Some(r#"retention="sram""#)
    );
    assert_eq!(selected.power_mask, original.power_mask);
    assert_eq!(
        startup::bindings(selected).collect::<Vec<_>>(),
        [
            r#"loader_entry="reset""#,
            r#"update_receiver="application""#
        ]
    );
    assert_eq!(
        selected.transfer,
        purifier_profiles::boot::Transfer::LengthPrefixed
    );
}

#[test]
fn changing_the_persistence_backend_keeps_the_loader_and_reset_contract() {
    for model in BufferedModel::all() {
        let source = model.product();
        let original = Boot::for_product(source).unwrap();
        for (history, expected) in [
            (Retention::StartupSram, Some(r#"retention="sram""#)),
            (
                Retention::BackupRegisters,
                Some(r#"retention="backup_registers""#),
            ),
        ] {
            let board = Box::leak(Box::new(purifier_profiles::boards::Board {
                reservations: source.board.reservations.with_retention(history),
                ..*source.board
            }));
            let candidate = Product { board, ..*source };
            assert_eq!(retention::binding(board.reservations.retention()), expected);
            let configured = Boot::for_product(&candidate).unwrap();
            assert_eq!(
                configured.history,
                if history == Retention::BackupRegisters {
                    source.board.reset.history
                } else {
                    ColdHistory::Lost
                }
            );
            assert_eq!(
                Boot {
                    history: original.history,
                    ..configured
                },
                original
            );
            for flags in 0..64 {
                assert_eq!(
                    configured.reset_cause(flags << 25),
                    original.reset_cause(flags << 25)
                );
            }
            assert!(std::ptr::eq(candidate.loader, source.loader));
        }
    }
    assert_eq!(retention::binding(Retention::None), None);
}
