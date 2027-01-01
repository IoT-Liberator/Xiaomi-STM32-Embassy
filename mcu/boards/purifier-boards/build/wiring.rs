//! Only claim a peripheral or retain a GPIO when it is physically routed.
use purifier_profiles::boards::{HostRouting, KeyLine};

const ROUTED_PADS: &[&str] = &[
    "rail",
    "release",
    "lid",
    "buzzer_enable",
    "ionizer",
    "plasma",
    "uv",
    "red_timer",
    "idle_high",
    "sensor_aux",
    "key2",
    "key3",
    "gestures_tx",
];

/// Register the same vocabulary even for the HAL-free host library.
pub fn register() {
    for role in ROUTED_PADS {
        println!("cargo:rustc-check-cfg=cfg(wired, values({role:?}))");
    }
}

pub fn emit(routes: &HostRouting) {
    for role in ROUTED_PADS {
        if routes.pin(role).is_some() {
            println!("cargo:rustc-cfg=wired={role:?}");
        }
    }
    let dedicated = matches!(routes.key_line, KeyLine::DedicatedInterrupt);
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

    let timers = [
        "red_timer",
        "green_timer",
        "orange_timer",
        "red",
        "green",
        "orange",
    ];
    let count = timers
        .iter()
        .filter(|role| routes.pin(role).is_some())
        .count();
    assert!(
        count == 0 || count == timers.len(),
        "a direct three-colour indicator requires three timers and three pins"
    );
}
