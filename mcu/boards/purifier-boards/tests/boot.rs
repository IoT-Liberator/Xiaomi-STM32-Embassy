//! Exercise the same build selectors that compile the application and board.
#[path = "../build/boot.rs"]
pub mod startup;

use purifier_profiles::{
    BufferedModel, Hardware, Model, Product, Target,
    boot::{Boot, ColdHistory},
    catalogue::Protocol,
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
