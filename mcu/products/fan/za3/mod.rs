//! Smartmi Standing Fan 2. Published model-number associations conflict.
use super::{HELD_STOP_CONTROLS, ProductSpec};
use appliance::{Evidence, Execution, Identity};
use smartmi_link::{Dialect, Protocol, Revision, Startup};

/// Radio identity and application configuration for ZA3.
pub const PRODUCT: ProductSpec = ProductSpec {
    identity: Identity {
        id: "za3",
        name: "Smartmi Standing Fan 2",
        model_number: Evidence::Unknown,
    },
    board: &fan_boards::ZA3_BOARD,
    execution: Execution::Cooperative,
    gears: super::wind::GEARS,
    controls: HELD_STOP_CONTROLS,
    protocol: Protocol {
        model: "zhimi.fan.za3",
        dialect: Dialect::Legacy,
        ble_product: 1059,
        revisions: &[Revision {
            version: "0013",
            ble_version: 1234,
        }],
        startup: Startup::ModelFirst,
        identity_requests: true,
    },
}
.checked();
