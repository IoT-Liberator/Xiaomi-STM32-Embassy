//! Exercise the same build selectors that compile the application and board.
#[path = "../build/boot.rs"]
pub mod startup;

use purifier_models::{
    Hardware, Model,
    boot::{Boot, ColdHistory},
};

#[test]
fn changing_the_history_supply_never_selects_another_entry_receiver_or_crc_source() {
    for model in Model::ALL {
        let expected: &[&str] = match model.hardware() {
            Hardware::Mb3 => &[
                r#"loader_entry="call""#,
                r#"update_receiver="slot_flag""#,
                "slot_image",
            ],
            Hardware::Meb1 => &[
                r#"loader_entry="reset""#,
                r#"update_receiver="application""#,
            ],
            Hardware::Mb5 | Hardware::Vb4 | Hardware::Za1 => {
                &[r#"loader_entry="reset""#, r#"update_receiver="page_mark""#]
            }
        };
        let design = model.hardware().boot();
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
