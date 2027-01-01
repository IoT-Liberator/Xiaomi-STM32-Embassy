//! Select the product's image contract and the board's compatible PAC.
#[path = "build/boot.rs"]
mod boot;
use processors::PeripheralMap;
use std::{env, fs, path::PathBuf};
#[path = "../../products/purifier/selection.rs"]
mod selection;

fn main() {
    let target = selection::select().and_then(purifier_profiles::Target::selected);
    println!("cargo:rustc-check-cfg=cfg(stm32f4)");
    println!("cargo:rustc-check-cfg=cfg(note_sequencer)");
    if let Some(selected) = target
        && matches!(
            selected.product().board.buzzer,
            purifier_profiles::boards::Buzzer::Sequenced | purifier_profiles::boards::Buzzer::Chime
        )
    {
        println!("cargo:rustc-cfg=note_sequencer");
    }
    boot::select(target.and_then(purifier_profiles::Target::boot));
    if let Some(target) = target {
        let key = target
            .product()
            .board
            .key
            .replace('-', "_")
            .to_ascii_uppercase();
        assert!(
            env::var_os(format!("CARGO_FEATURE_WIRING_{key}")).is_some(),
            "use the {} wiring required by {} through cargo xtask",
            target.product().board.key,
            target.id()
        );
    }
    if env::var_os("CARGO_FEATURE_HAL").is_none() {
        return;
    }
    let Some(purifier_profiles::Target::Buffered(model)) = target else {
        panic!("HAL pin handles require a product with buffered peripheral bindings")
    };
    let processor = model.product().board.processor;
    match processor.hal {
        PeripheralMap::Stm32f412re => println!("cargo:rustc-cfg=stm32f4"),
        PeripheralMap::Stm32f103rc | PeripheralMap::Stm32f103re => {}
        PeripheralMap::Stm32f030c8 => {
            panic!("the F030 peripheral map uses the direct register adapter")
        }
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo sets OUT_DIR"));
    fs::write(
        out.join("active_target.rs"),
        format!(
            "const ACTIVE_MODEL: purifier_profiles::Model = purifier_profiles::Model::{model:?};"
        ),
    )
    .expect("write selected board target");
}
