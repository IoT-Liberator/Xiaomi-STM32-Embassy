//! Select the product's image contract and the board's compatible PAC.
#[path = "build/bindings.rs"]
mod bindings;
#[path = "build/boot.rs"]
mod boot;
#[path = "build/retention.rs"]
mod retention;
#[path = "build/wiring.rs"]
mod wiring;
use processors::PeripheralMap;
use std::env;
#[path = "../../products/purifier/selection.rs"]
mod selection;

fn main() {
    wiring::register();
    println!("cargo:rustc-check-cfg=cfg(reset_around_held_pad)");
    println!("cargo:rustc-check-cfg=cfg(drive_remap, values(\"value\", \"bit\"))");
    println!("cargo:rustc-check-cfg=cfg(tone_timer, values(\"8\", \"14\"))");
    let target = selection::select().and_then(purifier_profiles::Target::selected);
    println!("cargo:rustc-check-cfg=cfg(stm32f4)");
    println!("cargo:rustc-check-cfg=cfg(fixed_buzzer_gate)");
    if let Some(selected) = target
        && matches!(
            selected.product().board.buzzer,
            purifier_profiles::boards::Buzzer::Gate
        )
    {
        println!("cargo:rustc-cfg=fixed_buzzer_gate");
    }
    boot::select(target.and_then(purifier_profiles::Target::boot));
    println!("cargo:rustc-check-cfg=cfg(retention, values(\"sram\", \"backup_registers\"))");
    if let Some(target) = target {
        let retention = target.product().board.reservations.retention();
        if env::var_os("CARGO_FEATURE_HAL").is_some()
            && let Some(binding) = retention::binding(retention)
        {
            println!("cargo:rustc-cfg={binding}");
        }
        assert!(
            target.boot().is_none() || retention::binding(retention).is_some(),
            "a buffered boot contract requires a retained state backend"
        );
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
    let board = model.product().board;
    let routes = board.schematic().expect("HAL target requires a pin map");
    let plan = model
        .product()
        .resolve_resources()
        .unwrap_or_else(|error| panic!("{}: {error:?}", model.id()))
        .buffered()
        .expect("HAL target requires buffered resources");
    let source = std::path::Path::new(routes.definition).file_name().unwrap();
    println!(
        "cargo:rustc-env=PURIFIER_BOARD_FILE={}",
        source.to_string_lossy()
    );
    if routes.handoff_high.is_some() {
        println!("cargo:rustc-cfg=reset_around_held_pad");
    }
    let timebase = routes.timebase;
    assert!(
        env::var_os(format!("CARGO_FEATURE_TIMEBASE_TIM{timebase}")).is_some(),
        "the controller requires the TIM{timebase} time driver"
    );
    println!("cargo:rustc-cfg=tone_timer=\"{}\"", plan.buzzer.timer.timer);
    if !matches!(board.processor.hal, PeripheralMap::Stm32f412re) {
        let remap = match plan.motor.timer.timer {
            2 => "value",
            4 => "bit",
            _ => panic!("missing AFIO adapter for {:?}", plan.motor.timer),
        };
        println!("cargo:rustc-cfg=drive_remap={remap:?}");
    }
    wiring::emit(&routes);
    bindings::emit(&plan);
    let processor = board.processor;
    match processor.hal {
        PeripheralMap::Stm32f412re => println!("cargo:rustc-cfg=stm32f4"),
        PeripheralMap::Stm32f103rc | PeripheralMap::Stm32f103re => {}
        PeripheralMap::Stm32f030c8 => {
            panic!("the F030 peripheral map uses the direct register adapter")
        }
    }
    println!("cargo:rustc-env=PURIFIER_BOARD_PRODUCT={}", model.id());
}
