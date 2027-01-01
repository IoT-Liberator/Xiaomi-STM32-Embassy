//! Smartmi Evaporative Humidifier 2. Water level uses raw MIoT units.
//! The auxiliary pair has no confirmed relation to the fan speed.
use super::{Limits, ProductSpec, ReferenceProfile};
use appliance::{Evidence, Execution, Identity};
use smartmi_link::{Dialect, Protocol, Revision, Startup};

/// Electrical map, admissible requests and numeric MIoT contract.
pub const PRODUCT: ProductSpec = ProductSpec {
    identity: Identity {
        id: "ca4",
        name: "Smartmi Evaporative Humidifier 2",
        model_number: Evidence::Confirmed("CJXJSQ04ZM"),
    },
    board: &humidifier_boards::CA4_BOARD,
    execution: Execution::Cooperative,
    limits: Limits {
        min_humidity: 30,
        max_humidity: 80,
        max_brightness: 2,
        max_water_raw: 128,
        max_speed_rpm: 2000,
    },
    observed: ReferenceProfile {
        target_humidity: 70,
        brightness: 2,
        dry: true,
        alarm: true,
        auxiliary_byte: 0,
        auxiliary_word: 200,
        reserved_writes: &[(2, 3)],
    },
    protocol: Protocol {
        model: "zhimi.humidifier.ca4",
        dialect: Dialect::Numeric,
        ble_product: 1366,
        revisions: &[Revision {
            version: "0017",
            ble_version: 17,
        }],
        startup: Startup::VersionFirst,
        identity_requests: false,
    },
}
.checked();
