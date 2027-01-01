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
    pub artwork: Option<Artwork>,
    /// Interpretation of key and gesture events.
    pub controls: Controls,
}

/// Gestures are wired to inputs, independently of the presentation device.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Inputs {
    /// Timestamped key events.
    Panel(Controls),
    /// Two directly sampled key lines.
    Pair(KeyLayout),
}

/// Presentation surface. Removing a display does not remove local keys.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Ui {
    /// Grayscale presentation. Controller and pins belong to the PCB.
    Oled(Artwork),
    /// Numeric panel with a fixed set of symbols.
    Segmented {
        /// Highest supported panel-brightness level.
        brightness_max: u8,
    },
    /// No display or frame transport.
    None,
}

/// EEPROM records and independent write/verification units.
#[derive(Clone, Copy)]
pub enum Storage {
    /// Contiguous byte image, read in verified chunks.
    Records(SettingsMap),
    /// Individually addressed records.
    Sparse(crate::storage::SparseLayout),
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
    /// Physical inputs and gesture assignment.
    pub inputs: Inputs,
    /// Presentation device.
    pub ui: Ui,
    /// Nominal speed and optional airflow calibration.
    pub motor: &'static SpeedProfile,
    /// External property contract.
    pub protocol: Protocol,
    /// Drive waveform, tachometer and safety envelope.
    pub drive: crate::motor::Drive,
    /// Fitted treatment stages.
    pub treatment: crate::wire::Treatment,
    /// Optional lamp group, acoustic renderer and related peripheral settings.
    pub outputs: Option<crate::outputs::OutputProfile>,
    /// Persistent record map, independent of the wire dialect.
    pub storage: Storage,
}

impl Product {
    /// Check individual component requirements. Pin ownership and timing are
    /// resolved by the board. Linker budgets apply after these adapter checks.
    pub const fn check_bindings(&self) -> Result<(), &'static str> {
        use crate::{boards::Routing, motor::Drive};
        if let Routing::Segment(pins) = self.board.routing {
            if matches!(self.ui, Ui::Segmented { .. }) && pins.panel.is_none() {
                return Err("segmented presentation requires a panel bus");
            }
            if let Execution::AsyncTasks = self.execution {
                return Err(
                    "register inputs require cooperative polling, no interrupt wake source is bound",
                );
            }
            if let (Some((storage, _)), Some(sensor)) = (pins.eeprom.peripheral, pins.climate)
                && storage == sensor.instance
            {
                return Err("polled EEPROM and climate drivers require distinct I2C controllers");
            }
        }
        let buffered = matches!(self.board.routing, Routing::Hal(_));
        match self.drive {
            Drive::Timer(_) if !buffered => {
                return Err("register waveform generator requires a whole-Hz pulse drive");
            }
            Drive::Pulse(pulse)
                if !buffered && !matches!(pulse.open, crate::motor::OpeningPolicy::StopOnEdge) =>
            {
                return Err("sampled door contact requires immediate cancellation on opening");
            }
            Drive::Pulse(pulse)
                if !buffered
                    && !matches!(
                        pulse.restart,
                        crate::motor::RestartPolicy::ConfirmationOrPower
                    ) =>
            {
                return Err("power-key recovery requires a local power acknowledgement");
            }
            Drive::Pulse(pulse) if pulse.pulses_per_rev == 0 => {
                return Err("tachometer requires at least one edge per revolution");
            }
            Drive::Pulse(_) if buffered && !self.board.supports_direct_32bit_period() => {
                return Err(
                    "whole-Hz pulse drive needs a 32-bit unprescaled timer on this adapter",
                );
            }
            _ => {}
        }
        match self.ui {
            Ui::Oled(_) if self.board.buses.spi.is_none() => {
                return Err("OLED requires a routed SPI bus and display control pins");
            }
            Ui::Oled(_) if !buffered => return Err("register adapter has no OLED frame transport"),
            Ui::Segmented { .. } if buffered => {
                return Err("segment display requires a panel bus and strobe pins");
            }
            _ => {}
        }
        match self.inputs {
            Inputs::Panel(_) if !buffered => {
                return Err("key events require a timestamped input producer");
            }
            Inputs::Pair(_) if buffered => {
                return Err("two-key scanner requires two sampled GPIO inputs");
            }
            _ => {}
        }
        match self.storage {
            Storage::Records(_) if !buffered => {
                return Err("record image requires the chunked EEPROM reader");
            }
            Storage::Sparse(_) if buffered => {
                return Err("sparse records require the individually addressed EEPROM driver");
            }
            _ => {}
        }
        if !buffered && matches!(self.protocol, Protocol::Properties(_)) {
            return Err("the register UART session only implements numeric property maps");
        }
        if buffered && self.outputs.is_none() {
            return Err("lamp driver requires channel calibration");
        }
        if !buffered && self.outputs.is_some() {
            return Err("calibrated lamp groups require PWM output channels");
        }
        if !buffered && (self.treatment.uv || self.treatment.ionizer || self.treatment.plasma) {
            return Err("air treatment requires a wired stage enable output");
        }
        Ok(())
    }

    /// Build the same radio and motor projection used at boot.
    pub const fn control(&self, model: crate::Model) -> crate::wire::Product {
        let wire = match self.protocol {
            Protocol::Properties(p) => *p,
            Protocol::Numeric(p) => p.buffered(self.motor),
        };
        let panel = self.panel();
        crate::wire::Product {
            model,
            panel,
            motor: self.drive.buffered(self.board),
            treatment: self.treatment,
            wire: wire.with_display(panel.artwork.is_some()),
            speeds: self.motor,
        }
    }

    /// Key semantics remain available on a display-less buffered controller.
    pub const fn panel(&self) -> Panel {
        let Inputs::Panel(controls) = self.inputs else {
            panic!("event consumer requires timestamped keys")
        };
        let artwork = match self.ui {
            Ui::Oled(artwork) => Some(artwork),
            Ui::None => None,
            Ui::Segmented { .. } => panic!("segment panel uses a symbol map"),
        };
        Panel { controls, artwork }
    }
}

/// Maximum rated filter time for the shared counter in hours.
pub const FILTER_HOURS_MB5_VB4: u16 = 7000;

// Each registry entry is both a module declaration and a typed selector.
// A missing registration cannot leave a second selectable copy behind.
macro_rules! declarations {
    (buffered: $($name:ident => $module:ident,)* ;
     polled: $($short:ident => $segment:ident,)*) => {
        $(#[cfg($module)] pub mod $module;)*
        $(#[cfg($segment)] pub mod $segment;)*

        // Derive the control identity from the same row that declares the product.
        pub(crate) mod controls {
            $(#[cfg($module)]
            pub mod $module {
                /// Runtime projection for the control loop and host protocol.
                pub static CONTROL: crate::wire::Product =
                    super::super::$module::PRODUCT.control(crate::Model::$name);
            })*
        }
    };
}
crate::registry::products!(declarations);

#[cfg(any(mb4, mb4a))]
#[path = "three_c.rs"]
mod three_c;
