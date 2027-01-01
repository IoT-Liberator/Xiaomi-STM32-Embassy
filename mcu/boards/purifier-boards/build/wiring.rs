//! Only claim a peripheral or retain a GPIO when it is physically routed.
use purifier_profiles::boards::{KeyLine, Schematic};

// These output pads are latched low before the control task takes over.
// Debug reservations also claim GPIOs but leave pin modes untouched.
const CONTROLLED_PADS: &[&str] = &["ionizer", "strike", "plasma", "uv"];
const ROUTED_PADS: &[&str] = &[
    "rail",
    "release",
    "lid",
    "buzzer_enable",
    "pulled_high",
    "latched_pads",
    "floating_diagnostic",
    "high_speed_diagnostic",
    "idle_high",
    "sensor_aux",
    "key2",
    "key3",
    "gestures_tx",
];

/// Register the same vocabulary even for the HAL-free host library.
pub fn register() {
    for role in ROUTED_PADS.iter().chain(CONTROLLED_PADS) {
        println!("cargo:rustc-check-cfg=cfg(wired, values({role:?}))");
    }
}

pub fn emit(routes: &Schematic) {
    for role in ROUTED_PADS.iter().chain(CONTROLLED_PADS) {
        if routes.pin(role).is_some() {
            println!("cargo:rustc-cfg=wired={role:?}");
        }
    }
    if routes.handoff_high.is_some()
        || !routes.hold_high.is_empty()
        || routes.pulled_high.is_some()
        || CONTROLLED_PADS
            .iter()
            .any(|role| routes.pin(role).is_some())
    {
        println!("cargo:rustc-cfg=wired=\"latched_pads\"");
    }
    if routes.pulled_high.is_some() {
        println!("cargo:rustc-cfg=wired=\"pulled_high\"");
    }
    if let Some(style) = routes.diagnostic_style {
        let binding = match style {
            "very_high_af8" => "high_speed_diagnostic",
            "low_tx_floating_rx" => "floating_diagnostic",
            _ => panic!("unknown diagnostic port pad style {style}"),
        };
        println!("cargo:rustc-cfg=wired={binding:?}");
    }
    if routes.gestures.is_some() {
        println!("cargo:rustc-cfg=wired=\"gestures_tx\"");
    }
    if routes.serial.iter().any(|uart| {
        uart.control
            .iter()
            .any(|&(signal, _)| signal == "auxiliary")
    }) {
        println!("cargo:rustc-cfg=wired=\"sensor_aux\"");
    }
    let dedicated = matches!(routes.key_line, KeyLine::DedicatedRising);
    assert_eq!(
        dedicated,
        routes.pin("rear_button").is_some(),
        "the dedicated touch adapter requires an independent rear button"
    );
    println!("cargo:rustc-check-cfg=cfg(dedicated_touch)");
    if dedicated {
        println!("cargo:rustc-cfg=dedicated_touch");
    }
    println!("cargo:rustc-check-cfg=cfg(sensor_after_i2c)");
    if routes.sensor_after_i2c {
        println!("cargo:rustc-cfg=sensor_after_i2c");
    }
    println!("cargo:rustc-check-cfg=cfg(reader_before_display)");
    if routes.reader_before_display {
        println!("cargo:rustc-cfg=reader_before_display");
    }
}
