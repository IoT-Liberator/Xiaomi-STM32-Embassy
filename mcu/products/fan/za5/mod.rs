//! Smartmi Standing Fan 3. The two MCU revisions differ on lock restoration.
use super::{Buzzer, Controls, Lock, Mode, Panel, Percentage, ProductSpec};
use appliance::{Evidence, Execution, Identity};
use smartmi_link::{Dialect, Protocol, Revision, Startup};

const V18: Revision = Revision {
    version: "0018",
    ble_version: 18,
};

/// Fan settings, board map and observed numeric MIoT announcements.
pub const PRODUCT: ProductSpec = ProductSpec {
    identity: Identity {
        id: "za5",
        name: "Smartmi Standing Fan 3",
        model_number: Evidence::Inferred("ZLBPLDS05ZM"),
    },
    board: &fan_boards::ZA5_BOARD,
    execution: Execution::Cooperative,
    gears: super::wind::GEARS,
    controls: Controls {
        panel: Panel::SpeedSwingAndStop,
        percentage: Percentage::StartInSelectedMode,
        show_gear_on_boot: true,
        min_angle: 30,
        max_angle: 120,
        brightness_max: 100,
        brightness_at_boot: 100,
        buzzer: Buzzer::Switch,
        lock: Lock::Checkpoint { restore_in: V18 },
        mode_without_storage: Mode::Natural,
        angle_without_storage: 120,
        max_delay_seconds: 36_000,
    },
    protocol: Protocol {
        model: "zhimi.fan.za5",
        dialect: Dialect::Numeric,
        ble_product: 2334,
        revisions: &[
            V18,
            Revision {
                version: "0024",
                ble_version: 24,
            },
        ],
        startup: Startup::ModelFirst,
        identity_requests: true,
    },
}
.checked();
