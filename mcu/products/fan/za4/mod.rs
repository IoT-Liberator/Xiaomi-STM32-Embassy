//! Smartmi Standing Fan 2S. The printed model and PCB revision remain unresolved.
use super::{HELD_STOP_CONTROLS, ProductSpec};
use appliance::{Evidence, Execution, Identity};
use smartmi_link::{Dialect, Protocol, Revision, Startup};

/// Both observed MCU versions use the same controls and joint radio identity.
pub const PRODUCT: ProductSpec = ProductSpec {
    identity: Identity {
        id: "za4",
        name: "Smartmi Standing Fan 2S",
        model_number: Evidence::Unknown,
    },
    board: &fan_boards::ZA4_BOARD,
    execution: Execution::Cooperative,
    gears: super::wind::GEARS,
    controls: HELD_STOP_CONTROLS,
    protocol: Protocol {
        model: "zhimi.fan.za4",
        dialect: Dialect::Legacy,
        ble_product: 1058,
        revisions: &[
            Revision {
                version: "0013",
                ble_version: 1234,
            },
            Revision {
                version: "0014",
                ble_version: 14,
            },
        ],
        startup: Startup::ModelFirst,
        identity_requests: true,
    },
}
.checked();
