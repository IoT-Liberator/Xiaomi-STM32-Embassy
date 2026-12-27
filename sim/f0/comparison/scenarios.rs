//! Public protocol assertions shared by the strict candidate test and the
//! privately supplied reference. Each script starts at a fresh power cycle.

/// Ordered UART announcements, excluding framing. Legacy BLE versions
/// can differ from the MCU version advertised in the same session.
pub fn identity(selector: u32) -> [&'static str; 3] {
    match selector {
        1 => [
            "mcu_version 0017",
            "model zhimi.humidifier.ca4",
            "ble_config set 1366 0017",
        ],
        2 => [
            "model zhimi.fan.za3",
            "mcu_version 0013",
            "ble_config set 1059 1234",
        ],
        3 => [
            "model zhimi.fan.za4",
            "mcu_version 0014",
            "ble_config set 1058 0014",
        ],
        4 => [
            "model zhimi.fan.za5",
            "mcu_version 0024",
            "ble_config set 2334 0024",
        ],
        8 => [
            "model zhimi.fan.za4",
            "mcu_version 0013",
            "ble_config set 1058 1234",
        ],
        9 => [
            "model zhimi.fan.za5",
            "mcu_version 0018",
            "ble_config set 2334 0018",
        ],
        _ => panic!("missing announcements"),
    }
}

#[derive(Clone, Copy)]
pub struct Case {
    pub name: &'static str,
    pub command: &'static str,
    pub expected: &'static str,
}

const fn case(name: &'static str, command: &'static str, expected: &'static str) -> Case {
    Case {
        name,
        command,
        expected,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Fixture {
    Standard,
    NoEeprom,
    InitializePreferences(u8),
    Sustained,
    AfterClimateSample([u8; 6]),
}

pub type Script = (Fixture, &'static [Case]);

pub fn scripts(selector: u32) -> &'static [Script] {
    use Fixture::*;
    match selector {
        1 => &[
            (Standard, HUMIDIFIER),
            (Standard, PANEL),
            (InitializePreferences(1), INITIAL_PREFERENCES),
            (
                AfterClimateSample([0x66, 0x66, 0x93, 0x80, 0, 0xa2]),
                CA4_SAMPLE,
            ),
            (AfterClimateSample([0x4c, 0, 0xbc, 0x80, 0, 0xa2]), CA4_COOL),
            (
                AfterClimateSample([0x10, 0, 0xef, 0x80, 0, 0xa2]),
                CA4_FREEZING,
            ),
        ],
        2 | 3 | 8 => &[
            (Standard, LEGACY),
            (Standard, LEGACY_EDGES),
            (NoEeprom, LEGACY_NO_EEPROM),
            (Sustained, LEGACY_SWEEP),
        ],
        4 | 9 => &[
            (Standard, NUMERIC),
            (Standard, NUMERIC_EDGES),
            (NoEeprom, NUMERIC_NO_EEPROM),
            (AfterClimateSample(ZA5_FRAME), ZA5_SAMPLE),
            (Standard, SPLIT_STOP),
            (Standard, ZA5_SEPARATE),
        ],
        _ => panic!("missing scenario set"),
    }
}

// Both peers receive the same CRC-bearing bytes. Wait for a completed
// bus transfer so startup placeholders cannot satisfy the oracle.
pub const ZA5_FRAME: [u8; 6] = [0x60, 0, 0xd4, 0x98, 0, 0xfb];
const CA4_COOL: &[Case] = &[case(
    "climate_rounding",
    "get_properties 3 7 3 8 3 9",
    "result 3 7 0 7.0 3 8 0 44.5 3 9 0 50",
)];
const CA4_FREEZING: &[Case] = &[case(
    "climate_negative",
    "get_properties 3 8 3 7 3 9",
    "result 3 8 0 -29.3 3 7 0 -34.1 3 9 0 50",
)];
const CA4_SAMPLE: &[Case] = &[
    case(
        "climate",
        "get_properties 3 7 3 8 3 9",
        "result 3 7 0 25.0 3 8 0 77.0 3 9 0 50",
    ),
    case(
        "climate_reverse",
        "get_properties 3 9 3 8 3 7",
        "result 3 9 0 50 3 8 0 77.0 3 7 0 25.0",
    ),
];
const ZA5_SAMPLE: &[Case] = &[
    case(
        "climate",
        "get_properties 7 7 7 1",
        "result 7 7 0 20.6 7 1 0 59",
    ),
    case(
        "climate_reverse",
        "get_properties 7 1 7 7",
        "result 7 1 0 59 7 7 0 20.6",
    ),
];

// Removing the device at power-up differs from attaching erased storage.
// Keep measurements out of these reads so a missing sample cannot mask a
// settings regression.
const LEGACY_PANEL: &str = r#"get_prop "angle","buzzer""#;
const LEGACY_FALLBACK: &str = "result 0,0";
const LEGACY_NO_EEPROM: &[Case] = &[
    case("absent_cold", LEGACY_PANEL, LEGACY_FALLBACK),
    case("absent_enable", r#"set_power "on""#, OK),
    case("absent_running", LEGACY_PANEL, LEGACY_FALLBACK),
    case("absent_disable", r#"set_power "off""#, OK),
    case("absent_stopped", LEGACY_PANEL, LEGACY_FALLBACK),
];
const NUMERIC_PANEL: &str = "get_properties 2 7 2 5 4 3 5 1";
const NUMERIC_FALLBACK: &str = "result 2 7 0 0 2 5 0 120 4 3 0 0 5 1 0 false";
const NUMERIC_NO_EEPROM: &[Case] = &[
    case("absent_cold", NUMERIC_PANEL, NUMERIC_FALLBACK),
    case("absent_enable", "set_properties 2 1 true", "result 2 1 0"),
    case("absent_running", NUMERIC_PANEL, NUMERIC_FALLBACK),
    case("absent_disable", "set_properties 2 1 false", "result 2 1 0"),
    case("absent_stopped", NUMERIC_PANEL, NUMERIC_FALLBACK),
];

// A uniform synthetic memory pattern requests initialization on CA4.
// The candidate starts with no journal. Neither peer may start the motor.
const INITIAL_PREFERENCES: &[Case] = &[
    case(
        "initial_mode",
        "get_properties 2 1 2 6 2 8 2 5",
        "result 2 1 0 false 2 6 0 70 2 8 0 true 2 5 0 0",
    ),
    case(
        "initial_panel",
        "get_properties 4 1 5 2 6 1 7 5",
        "result 4 1 0 true 5 2 0 2 6 1 0 false 7 5 0 false",
    ),
    case("read_unavailable", "get_properties 2 3", "result 2 3 -4001"),
    case(
        "write_unavailable",
        "set_properties 2 3 1",
        "result 2 3 -4002",
    ),
    case("confirm_off", "set_properties 2 1 false", "result 2 1 0"),
    case(
        "retained_mode",
        "get_properties 2 1 2 6 2 8",
        "result 2 1 0 false 2 6 0 70 2 8 0 true",
    ),
    case(
        "retained_panel",
        "get_properties 4 1 5 2 6 1",
        "result 4 1 0 true 5 2 0 2 6 1 0 false",
    ),
];

const HUMIDIFIER: &[Case] = &[
    case("power_off", "set_properties 2 1 false", "result 2 1 0"),
    case(
        "mixed_targets",
        "set_properties 2 6 29 2 6 81 2 6 33",
        "result 2 6 -4002 2 6 -4002 2 6 0",
    ),
    case("last_valid", "get_properties 2 6", "result 2 6 0 33"),
    case(
        "clear_switches",
        "set_properties 2 8 false 6 1 false 4 1 false",
        "result 2 8 0 6 1 0 4 1 0",
    ),
    case(
        "read_switches",
        "get_properties 2 8 6 1 4 1",
        "result 2 8 0 false 6 1 0 false 4 1 0 false",
    ),
    case(
        "minimum",
        "set_properties 5 2 0 2 6 30",
        "result 5 2 0 2 6 0",
    ),
    case(
        "minimum_read",
        "get_properties 5 2 2 6",
        "result 5 2 0 0 2 6 0 30",
    ),
    case("maximum", "set_properties 2 6 80", "result 2 6 0"),
    case("above_range", "set_properties 2 6 81", "result 2 6 -4002"),
    case("preserved", "get_properties 2 6", "result 2 6 0 80"),
    case(
        "model_request",
        "MIIO_model_req",
        r#"error "command error" -5001"#,
    ),
    case(
        "idle_counter_and_fields",
        "get_properties 2 9 2 10 2 11",
        "result 2 9 0 0 2 10 0 0 2 11 0 200",
    ),
];

const OK: &str = r#"result "ok""#;
const LEGACY: &[Case] = &[
    case("power_off", r#"set_power "off""#, OK),
    case(
        "speed_while_off",
        "set_speed_level 45",
        r#"error "device_poweroff" -6011"#,
    ),
    case("indicator", "set_led_b 1", OK),
    case("buzzer", "set_buzzer 1", OK),
    case("lock", r#"set_child_lock "on""#, OK),
    case(
        "read_panel",
        r#"get_prop "angle_enable","angle","child_lock","buzzer","led_b","poweroff_time""#,
        r#"result "off",120,"on",1,1,0"#,
    ),
    case("preset", "set_fan_level 3", OK),
    case(
        "read_preset",
        r#"get_prop "power","mode","fan_level","speed_level","natural_level""#,
        r#"result "on","normal",3,74,0"#,
    ),
    case("natural", "set_natural_level 61", OK),
    case("straight", "set_speed_level 23", OK),
    case(
        "straight_read",
        r#"get_prop "mode","speed_level","natural_level","fan_level""#,
        r#"result "normal",23,0,1"#,
    ),
    case(
        "zero_speed",
        "set_speed_level 0",
        r#"error "invalid arg" -5001"#,
    ),
];

const NUMERIC: &[Case] = &[
    case("power_off", "set_properties 2 1 false", "result 2 1 0"),
    case("bad_preset", "set_properties 2 2 0", "result 2 2 -4003"),
    case(
        "angle_while_off",
        "set_properties 2 5 60",
        "result 2 5 -4004",
    ),
    case("preset", "set_properties 2 2 2", "result 2 2 0"),
    case(
        "read_preset",
        "get_properties 2 1 2 2 2 7 6 8",
        "result 2 1 0 true 2 2 0 2 2 7 0 1 6 8 0 35",
    ),
    case("natural", "set_properties 2 7 0", "result 2 7 0"),
    case("percentage", "set_properties 6 8 45", "result 6 8 0"),
    case(
        "read_percentage",
        "get_properties 2 2 2 7 6 8",
        "result 2 2 0 2 2 7 0 0 6 8 0 45",
    ),
    case("higher_preset", "set_properties 2 2 3", "result 2 2 0"),
    case(
        "read_higher",
        "get_properties 2 2 2 7 6 8",
        "result 2 2 0 3 2 7 0 0 6 8 0 74",
    ),
];

// Isolate each boundary sweep from the mode changes in the first script.
const PANEL: &[Case] = &[
    case("panel_off", "set_properties 2 1 false", "result 2 1 0"),
    case("typed_power", "set_properties 2 1 1", "result 2 1 -4002"),
    case("panel_low", "set_properties 5 2 0", "result 5 2 0"),
    case("panel_high", "set_properties 5 2 2", "result 5 2 0"),
    case("panel_invalid", "set_properties 5 2 3", "result 5 2 -4002"),
    case(
        "panel_read",
        "get_properties 5 2 2 1",
        "result 5 2 0 2 2 1 0 false",
    ),
    case(
        "version_request",
        "MIIO_mcu_version_req",
        r#"error "command error" -5001"#,
    ),
];

/// Each dial position has two independent wire encodings. Read both the
/// level and the requested percentage after every write.
macro_rules! edges {
    ($(($percent:literal, $level:literal)),*) => {
        const LEGACY_EDGES: &[Case] = &[
            case("enable_speed", r#"set_power "on""#, OK),
            $(
                case(concat!("speed_", $percent), concat!("set_speed_level ", $percent), OK),
                case(concat!("read_", $percent), r#"get_prop "fan_level","speed_level""#,
                    concat!("result ", $level, ",", $percent)),
            )*
        ];
        const NUMERIC_EDGES: &[Case] = &[
            $(
                case(concat!("speed_", $percent), concat!("set_properties 6 8 ", $percent), "result 6 8 0"),
                case(concat!("read_", $percent), "get_properties 2 2 6 8",
                    concat!("result 2 2 0 ", $level, " 6 8 0 ", $percent)),
            )*
        ];
    };
}

edges!((27, 1), (28, 2), (54, 2), (55, 3), (80, 3), (81, 4));

// Issue ON and OFF in distinct transactions. A separate candidate test
// also requires the final OFF in a single multi-property transaction.
const SPLIT_STOP: &[Case] = &[
    case("split_on", "set_properties 2 1 true", "result 2 1 0"),
    case("split_running", "get_properties 2 1", "result 2 1 0 true"),
    case("split_off", "set_properties 2 1 false", "result 2 1 0"),
    case("split_stopped", "get_properties 2 1", "result 2 1 0 false"),
];

// Split the settings so a rejected batch cannot mask a readback or
// turn a countdown phase difference into a parsing difference.
const ZA5_SEPARATE: &[Case] = &[
    case("separate_lock", "set_properties 3 1 true", "result 3 1 0"),
    case("brightness", "set_properties 4 3 67", "result 4 3 0"),
    case(
        "stopped",
        "get_properties 2 1 3 1 4 3",
        "result 2 1 0 false 3 1 0 true 4 3 0 67",
    ),
    case("start", "set_properties 2 1 true", "result 2 1 0"),
    case("separate_mode", "set_properties 2 7 0", "result 2 7 0"),
    case("angle", "set_properties 2 5 63", "result 2 5 0"),
    case(
        "swinging",
        "get_properties 2 7 2 5 2 3",
        "result 2 7 0 0 2 5 0 63 2 3 0 true",
    ),
    case("disable_swing", "set_properties 2 3 false", "result 2 3 0"),
    case(
        "stationary",
        "get_properties 2 7 2 5 2 3",
        "result 2 7 0 0 2 5 0 63 2 3 0 false",
    ),
    case("delay", "set_properties 2 10 5", "result 2 10 0"),
    case("cancel", "set_properties 2 10 0", "result 2 10 0"),
    case(
        "still_on",
        "get_properties 2 10 2 1",
        "result 2 10 0 0 2 1 0 true",
    ),
    case("stop", "set_properties 2 1 false", "result 2 1 0"),
];

// A synthetic input trace for both peers. Leave each input undriven
// until its first event. A level here has no assigned physical meaning.
pub const EDGE_MS: u32 = 10;
pub const FIRST_EDGE_MS: u32 = 2200;
pub const FIRST_STOP_MS: u32 = 3400;
pub const STOP_PERIOD_MS: u32 = 4200;
pub const HOLD_MS: u32 = 80;

pub fn feedback(ms: u32) -> Option<bool> {
    let ticks = ms.checked_sub(FIRST_EDGE_MS)? / EDGE_MS;
    Some(ticks.is_multiple_of(2))
}

pub fn stop_level(ms: u32) -> Option<bool> {
    Some(ms.checked_sub(FIRST_STOP_MS)? % STOP_PERIOD_MS < HOLD_MS)
}

// Keep the lock asserted throughout a long sweep. Expected gear values
// are written out independently of the application's percentage mapping.
macro_rules! sweep {
    ($(($percent:literal, $level:literal)),* $(,)?) => {
        const LEGACY_SWEEP: &[Case] = &[
            case("sweep_lock", r#"set_child_lock "on""#, OK),
            case("sweep_start", r#"set_power "on""#, OK),
            $(
                case(concat!("sweep_set_", $percent), concat!("set_speed_level ", $percent), OK),
                case(concat!("sweep_get_", $percent),
                    r#"get_prop "fan_level","speed_level","natural_level""#,
                    concat!("result ", $level, ",", $percent, ",0")),
            )*
            case("sweep_running", r#"get_prop "power","child_lock""#, r#"result "on","on""#),
            case("sweep_stop", r#"set_power "off""#, OK),
            case("sweep_stopped", r#"get_prop "power""#, r#"result "off""#),
        ];
    };
}

sweep!(
    (1, 1),
    (24, 1),
    (25, 1),
    (26, 1),
    (27, 1),
    (28, 2),
    (34, 2),
    (35, 2),
    (36, 2),
    (49, 2),
    (50, 2),
    (51, 2),
    (54, 2),
    (55, 3),
    (60, 3),
    (65, 3),
    (66, 3),
    (67, 3),
    (70, 3),
    (73, 3),
    (74, 3),
    (75, 3),
    (76, 3),
    (79, 3),
    (80, 3),
    (81, 4),
    (82, 4),
    (90, 4),
    (99, 4),
    (100, 4),
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_inputs_include_every_pulse_and_both_edges() {
        assert_eq!(feedback(2199), None);
        assert_eq!(feedback(2200), Some(true));
        assert_eq!(feedback(2209), Some(true));
        assert_eq!(feedback(2210), Some(false));
        assert_eq!(stop_level(3399), None);
        for at in [3400, 7600, 11800, 16000] {
            assert_ne!(stop_level(at - 1), Some(true));
            assert_eq!(stop_level(at), Some(true));
            assert_eq!(stop_level(at + 79), Some(true));
            assert_eq!(stop_level(at + 80), Some(false));
        }
    }
}
