//! One declaration per purifier. Start at the selector's mod.rs.
//! Board contracts live in boards/purifier, calibrated speeds in motor.rs,
//! and the factory property map in protocol.rs. The toolchain uses the
//! very same selection for building, inspection and simulation.
//! See registry.rs for the files needed to register another product.
#[cfg(buffered_product)]
use crate::protocol;
use crate::segmented as numeric;
#[cfg(polled_product)]
use crate::storage::{FilterRecord, PreferenceMap, SparseLayout};
use crate::{Board, boot::Loader};
use appliance::{Evidence, Execution, Identity};
use purifier_core::profile::SpeedProfile;

/// Local controls, in the order of the two active-low inputs.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum KeyLayout {
    /// A combined power and mode key, then a brightness key.
    Combined,
    /// Separate power and mode keys with a long press to toggle lock.
    ModeWithLock,
    /// Separate power and mode keys. Mode wakes a dark display on tap
    /// and clears the child lock during a seven-second hold.
    ModeWithWake,
}

/// Settings codecs for byte-addressed images. The same codec may serve
/// different boards or products. Sparse records have their own schema.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SettingsMap {
    /// Full EEPROM including calibrated speed and airflow records.
    FullRecords,
    /// Short settings prefix with plasma and UV fields.
    CompactRecords,
    /// Field map shared by the 4 and 4 Pro.
    FourRecords,
    /// Settings and gas sensor history.
    GasRecords,
}

/// Control roles are application semantics. GPIO routes are defined on the PCB.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Controls {
    /// Capacitive mode surface and a separate rear key.
    TouchAndRear,
    /// Power, mode, treatment, brightness.
    FourKeys,
    /// Power, mode, brightness.
    ThreeKeys,
    /// Local panel with serial gesture recognition.
    SerialGestures,
}

/// Physical likeness used in fault and maintenance illustrations.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Artwork {
    /// Mi Air Purifier 3H.
    ThreeH,
    /// Xiaomi Smart Air Purifier Elite.
    Elite,
    /// Xiaomi Smart Air Purifier 4.
    Four,
    /// Xiaomi Smart Air Purifier 4 Pro.
    FourPro,
    /// Smartmi Air Purifier.
    Smartmi,
}

/// Pair an illustration set with the actual key assembly.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Panel {
    /// Drawings of this enclosure and fitted stages.
    pub artwork: Artwork,
    /// Interpretation of key and gesture events.
    pub controls: Controls,
}

/// Only actual panel technologies are selectable for this application.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Ui {
    /// Grayscale presentation. Controller and pins belong to the PCB.
    Oled(Panel),
    /// Segment presentation and physical key roles.
    Segmented {
        /// Physical button roles.
        keys: KeyLayout,
        /// Highest supported panel-brightness level.
        brightness_max: u8,
    },
}

/// A property map is independent of the peripheral carrying its bytes.
#[derive(Clone, Copy)]
pub enum Protocol {
    /// Factory MIIO property bindings.
    Properties(&'static miio_device::profile::Profile),
    /// Numeric property layout with an explicit report schedule.
    Numeric(&'static numeric::ProtocolProfile),
}

impl Protocol {
    /// Full product identity sent to the radio.
    pub const fn radio_id(&self) -> &'static str {
        match self {
            Self::Properties(p) => p.model,
            Self::Numeric(p) => p.radio_id,
        }
    }
}

/// A declaration carries no build target, testing mode or distribution status.
pub struct Product {
    /// Selector and finished appliance nameplate.
    pub identity: Identity,
    /// Wiring, silicon and fitted components.
    pub board: &'static Board,
    /// Contract with the existing boot environment.
    pub loader: &'static Loader,
    /// Scheduling of the common control pass.
    pub execution: Execution,
    /// Presentation and user controls.
    pub ui: Ui,
    /// Nominal speed and optional airflow calibration.
    pub motor: &'static SpeedProfile,
    /// External property contract.
    pub protocol: Protocol,
    /// Fitted actuation and persistent records.
    pub equipment: Equipment,
}

/// Implemented sets of actuator and storage contracts. The choice does not
/// select the loader, clock tree or execution strategy.
#[derive(Clone, Copy)]
pub enum Equipment {
    /// Independently calibrated drive, fitted outputs and record map.
    Controlled(&'static Controlled),
    /// Pulse-driven motor and sparse EEPROM records.
    Pulse {
        /// Full drive envelope including speeds above Auto.
        limits: &'static purifier_core::motor::RpmLimits,
        /// Addresses and encodings of saved preferences and filter wear.
        storage: crate::storage::SparseLayout,
    },
}

/// Electrical drive and control data needed by the buffered adapter.
pub struct Controlled {
    /// Electrical motor contract.
    pub drive: crate::motor::MotorProfile,
    /// Fitted cleaning stages.
    pub treatment: crate::wire::Treatment,
    /// Light, sound and power output behavior.
    pub outputs: crate::outputs::OutputProfile,
    /// Record layout of the installed EEPROM.
    pub settings: SettingsMap,
}

impl Product {
    /// Check the implemented transport and device bindings before linking.
    /// The HAL can poll its buffered inputs or wait on their events. The
    /// register adapter has no wake interrupt or executor for input tasks.
    pub const fn check_bindings(&self) -> Result<(), &'static str> {
        use crate::boards::Routing;
        match (self.board.routing, self.equipment, self.protocol, self.ui) {
            (Routing::Hal(_), Equipment::Controlled(_), Protocol::Properties(_), Ui::Oled(_)) => {
                Ok(())
            }
            (
                Routing::Segment(pins),
                Equipment::Pulse { .. },
                Protocol::Numeric(_),
                Ui::Segmented { .. },
            ) => {
                // Both register drivers advance their own in-flight transactions.
                // Neither can yield a partially completed transfer to another owner.
                if let (Some((storage, _)), Some(sensor)) = (pins.eeprom.peripheral, pins.climate)
                    && storage == sensor.instance
                {
                    return Err(
                        "polled EEPROM and climate drivers require distinct I2C controllers",
                    );
                }
                match self.execution {
                    Execution::Cooperative => Ok(()),
                    Execution::AsyncTasks => Err(
                        "register inputs require cooperative polling, no interrupt wake source is bound",
                    ),
                }
            }
            (Routing::Hal(_), ..) => Err(
                "HAL adapter requires controlled outputs, property bindings and an OLED presenter",
            ),
            (Routing::Segment(_), ..) => {
                Err("register adapter requires pulse drive, numeric bindings and segment controls")
            }
        }
    }

    /// Derive the application input from the declaration during compilation.
    pub const fn controlled(&self) -> &'static Controlled {
        let Equipment::Controlled(equipment) = self.equipment else {
            panic!("buffered adapter requires drive and record bindings")
        };
        equipment
    }

    /// Build the same radio and motor projection used at boot.
    pub const fn control(&self, model: crate::Model) -> crate::wire::Product {
        let Protocol::Properties(wire) = self.protocol else {
            panic!("buffered adapter requires property bindings")
        };
        let equipment = self.controlled();
        crate::wire::Product {
            model,
            panel: self.panel(),
            motor: equipment.drive,
            treatment: equipment.treatment,
            wire: *wire,
            speeds: self.motor,
        }
    }

    /// Physical controls and artwork for the OLED presenter.
    pub const fn panel(&self) -> Panel {
        let Ui::Oled(panel) = self.ui else {
            panic!("OLED presenter requires panel controls and artwork")
        };
        panel
    }
}

/// Maximum rated filter time for the shared counter in hours.
pub const FILTER_HOURS_MB5_VB4: u16 = 7000;

// Each registry entry is both a module declaration and a typed selector.
// A missing registration cannot leave a second selectable copy behind.
macro_rules! declarations {
    (buffered: $($name:ident => $module:ident $feature:literal $path:literal,)* ;
     polled: $($short:ident => $segment:ident $option:literal $location:literal,)*) => {
        $(#[cfg(product=$feature)] #[path=$path] pub mod $module;)*
        $(#[cfg(product=$option)] #[path=$location] pub mod $segment;)*

        // Derive the control identity from the same row that declares the product.
        pub(crate) mod controls {
            $(#[cfg(product=$feature)]
            pub mod $module {
                /// Runtime projection for the control loop and host protocol.
                pub static CONTROL: crate::wire::Product =
                    super::super::$module::PRODUCT.control(crate::Model::$name);
            })*
        }
    };
}
crate::registry::products!(declarations);

#[cfg(any(product = "mb4", product = "mb4a"))]
#[path = "three_c.rs"]
mod three_c;
