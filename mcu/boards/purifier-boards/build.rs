//! Select the product's image contract and the board's compatible PAC.
#[path = "build/boot.rs"]
mod boot;
use processors::PeripheralMap;
use std::{env, fs, path::PathBuf};
#[path = "../../products/purifier/selection.rs"]
mod selection;

fn main() {
    selection::select();
    println!("cargo:rustc-check-cfg=cfg(stm32f4)");
    let mut selected = purifier_profiles::Target::all().filter(|target| {
        let id = target.id().to_ascii_uppercase();
        env::var_os(format!("CARGO_FEATURE_{id}")).is_some()
    });
    let target = selected.next();
    boot::select(target.and_then(purifier_profiles::Target::boot));
    if env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("arm") {
        let target = target.expect("build through cargo xtask with one selected product");
        assert!(selected.next().is_none(), "select exactly one product");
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
    let Some(purifier_profiles::Target::Oled(model)) = target else {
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
