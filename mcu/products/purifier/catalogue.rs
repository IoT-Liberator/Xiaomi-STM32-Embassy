//! One declaration per purifier. Start at the selector's mod.rs.
//! Board contracts live in boards/purifier, calibrated speeds in motor.rs,
//! and the factory property map in protocol.rs. The toolchain uses the
//! very same selection for building, inspection and simulation.
//! See registry.rs for the files needed to register another product.
use crate::numeric;
use crate::{Board, boot::Loader};
use appliance::{Evidence, Execution, Identity};
use purifier_core::profile::SpeedProfile;

pub use crate::segment_keys::KeyLayout;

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
        /// Digit and symbol positions, intensity and blanking behavior.
        layout: crate::segments::SegmentPanel,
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
    Numeric(numeric::Session),
}

impl Protocol {
    /// Full product identity sent to the radio.
    pub const fn radio_id(&self) -> &'static str {
        match self {
            Self::Properties(p) => p.model,
            Self::Numeric(p) => p.radio_id(),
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
    /// OEM precision for a validated single-shot sample, independent of the bus.
    pub sht4x_publication: Option<crate::sensors::Sht4xPublication>,
    /// Drive waveform, tachometer and safety envelope.
    pub drive: crate::motor::Drive,
    /// Fitted treatment stages.
    pub treatment: crate::wire::Treatment,
    /// Sensor power, tone rendering and any fitted indicator channels.
    pub outputs: crate::outputs::OutputProfile,
    /// Filter rating and rounding of the displayed life counter.
    pub filter_lifetime: purifier_core::filter::Lifetime,
    /// Persistent record map, independent of the wire dialect.
    pub storage: Storage,
}

impl Product {
    /// Check individual component requirements. Pin ownership and timing are
    /// resolved by the board. Linker budgets apply after these adapter checks.
    pub const fn check_bindings(&self) -> Result<(), &'static str> {
        use crate::{boards::Routing, motor::Drive};
        if let Err(reason) = self.board.check_i2c_roles() {
            return Err(reason);
        }
        if self.board.i2c_route(crate::devices::SHT3X).is_some()
            && self.board.i2c_route(crate::devices::SHT4X).is_some()
        {
            return Err("temperature and humidity acquisition requires at most one supported IC");
        }
        match self.board.gas_sensor() {
            Err(reason) => return Err(reason),
            Ok(Some(_)) if self.board.climate_sensor().is_none() => {
                return Err("the gas acquisition task requires a temperature and humidity sensor");
            }
            Ok(_) => {}
        }
        let lid_routed = matches!(self.board.hal_routes(), Some(routes) if routes.lid);
        if self.board.contacts.lid.is_some() != lid_routed {
            return Err("upper lid contact and physical input must be declared together");
        }
        if let Routing::Segment(pins) = self.board.routing {
            if self.gate_note().is_none() {
                return Err("register speaker requires a fixed gate waveform");
            }
            if matches!(self.ui, Ui::Segmented { .. }) && pins.panel.is_none() {
                return Err("segmented presentation requires a panel bus");
            }
            if let Execution::AsyncTasks = self.execution {
                return Err(
                    "register inputs require cooperative polling, no interrupt wake source is bound",
                );
            }
            if let Err(reason) = pins.check_i2c_ownership() {
                return Err(reason);
            }
        }
        if self.board.i2c_route(crate::devices::SHT4X).is_some() != self.sht4x_publication.is_some()
        {
            return Err(
                "select SHT4x publication precision exactly when a single-shot sensor is fitted",
            );
        }
        let buffered = matches!(self.board.routing, Routing::Hal(..));
        if self.drive.pulses_per_rev() == 0 {
            return Err("tachometer requires at least one edge per revolution");
        }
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
            Drive::Pulse(_) if buffered && !self.board.supports_direct_32bit_period() => {
                return Err(
                    "whole-Hz pulse drive needs a 32-bit unprescaled timer on this adapter",
                );
            }
            _ => {}
        }
        let display = match self.board.hal_routes() {
            Some(routes) => routes.display,
            None => None,
        };
        match self.ui {
            Ui::Oled(_) if self.board.buses.spi.is_none() => {
                return Err("OLED requires a routed SPI bus and display control pins");
            }
            Ui::Oled(_) if !buffered => return Err("register adapter has no OLED frame transport"),
            Ui::Oled(_)
                if !matches!(
                    (self.board.buses.spi, display),
                    (Some(port), Some(instance)) if port.instance == instance
                ) =>
            {
                return Err("OLED requires a routed SPI bus and display control pins");
            }
            Ui::Segmented { .. } if buffered => {
                return Err("buffered adapter has no GPIO segment transport");
            }
            _ => {}
        }
        if let Err(error) = self.check_inputs() {
            return Err(error);
        }
        if matches!(self.storage, Storage::Records(_)) && !buffered {
            return Err("record image requires the chunked EEPROM reader");
        }
        match self.protocol {
            Protocol::Properties(_) | Protocol::Numeric(numeric::Session::Buffered(_))
                if !buffered =>
            {
                return Err("poll/ack property bindings require the queued radio session");
            }
            _ => {}
        }
        self.check_outputs()
    }

    /// The register adapter can switch a single configured pitch on and off.
    pub const fn gate_note(&self) -> Option<crate::tone::Note> {
        use crate::{
            boards::Buzzer,
            tone::{SoundSet, Tone},
        };
        match (self.board.buzzer, self.outputs.sounds) {
            (Buzzer::Gate, SoundSet::Chirp) => Some(Tone::Key.notes(self.outputs.sounds)[0]),
            _ => None,
        }
    }

    /// Check the channels actually requested by this product. A board can
    /// leave any indicator group or high-voltage output unused.
    const fn check_outputs(&self) -> Result<(), &'static str> {
        use crate::boards::{Buzzer, Stages, indicators};
        use crate::outputs::{AirLamps, SensorSchedule};
        use crate::tone::SoundSet;

        if let Some(lamps) = self.outputs.indicators {
            let channels = match lamps.air {
                AirLamps::TwoChannelMix(_) => 2,
                AirLamps::OneOfThree { .. } | AirLamps::ThreeChannelMix(_) => 3,
            };
            let mut slot = 0;
            while slot < channels {
                if !indicators::drives(self.board.indicators, slot) {
                    return Err("air indicator calibration requires an unassigned PWM channel");
                }
                slot += 1;
            }
            if let Some(keys) = lamps.keys {
                let mut key = 0;
                while key < keys.bright.len() {
                    let lit = keys.standby[key] != 0
                        || keys.dark[key] != 0
                        || keys.dim[key] != 0
                        || keys.bright[key] != 0;
                    if lit && !indicators::drives(self.board.indicators, 3 + key) {
                        return Err("key indicator calibration requires an unassigned PWM channel");
                    }
                    key += 1;
                }
            }
        }
        if let Some(wiring) = self.board.schematic()
            && matches!(self.board.buzzer, Buzzer::Chime) != wiring.pin("strike").is_some()
        {
            return Err("the strike output must be present exactly for a chime circuit");
        }
        match (self.board.buzzer, self.outputs.sounds) {
            (Buzzer::Chime, SoundSet::StruckChime) | (Buzzer::Gate, SoundSet::Chirp) => {}
            (_, SoundSet::StruckChime) => return Err("chime requires a separate strike output"),
            (Buzzer::Chime, _) => return Err("fitted chime requires a strike and decay sequence"),
            (Buzzer::Gate, _) => return Err("single-tone timer cannot render a note sequence"),
            (Buzzer::Sequenced, _) => {}
        }
        if !matches!(self.outputs.sensor, SensorSchedule::Continuous)
            && !matches!(
                self.board.particle_control,
                crate::boards::ParticleControl::Scheduled { .. }
            )
        {
            return Err("sensor duty cycle requires a qualified control line");
        }
        if self.treatment.ionizer && !matches!(self.board.stages, Stages::Ionizer) {
            return Err("ionizer requires its own wired enable output");
        }
        if (self.treatment.uv || self.treatment.plasma)
            && !matches!(self.board.stages, Stages::PlasmaAndUv)
        {
            return Err("UV or plasma requires the corresponding wired treatment output");
        }
        Ok(())
    }

    const fn check_inputs(&self) -> Result<(), &'static str> {
        let (controls, routes) = match (self.inputs, self.board.hal_routes()) {
            (Inputs::Panel(controls), Some(routes)) => (controls, routes),
            (Inputs::Panel(_), None) => {
                return Err("key events require a timestamped input producer");
            }
            (Inputs::Pair(_), Some(_)) => {
                return Err("two-key scanner requires two sampled GPIO inputs");
            }
            (Inputs::Pair(_), None) => return Ok(()),
        };
        let gpio = !routes.shared_touch_reader && !routes.touch_irq;
        match controls {
            Controls::TouchAndRear
                if !routes.touch_irq
                    || !routes.rear
                    || self.board.i2c_route(crate::devices::TOUCH).is_none() =>
            {
                Err("touch and rear controls require the touch controller, IRQ and rear GPIO")
            }
            Controls::FourKeys
                if !routes.shared_touch_reader
                    || self.board.i2c_route(crate::devices::CKS05T).is_none() =>
            {
                Err("four-key controls require the CKS05T reader and its interrupt line")
            }
            Controls::ThreeKeys if routes.gpio < 3 || !gpio => {
                Err("three-key controls require three scanned GPIO keys")
            }
            Controls::SerialGestures
                if routes.gpio < 2 || !gpio || !self.board.has_gesture_uart(routes.gestures) =>
            {
                Err("serial gesture controls require the gesture UART and two scanned GPIO keys")
            }
            _ => Ok(()),
        }
    }

    /// Build the same radio and motor projection used at boot.
    pub const fn control(&self, model: crate::BufferedModel) -> crate::wire::Product {
        let wire = match self.protocol {
            Protocol::Properties(p) => {
                let mut wire = *p;
                let active =
                    crate::protocol::controls(self.motor, p.controls.favorite_rpm.is_some());
                // Bind level numbers to this installation. The direct RPM range
                // and brightness encoding remain properties of the wire contract.
                wire.controls.manual_levels = active.manual_levels;
                wire.controls.favorite_level_max = active.favorite_level_max;
                wire
            }
            Protocol::Numeric(numeric::Session::Buffered(p)) => p.bind(self),
            Protocol::Numeric(numeric::Session::Factory(p)) => {
                // Shared control consumes this declaration. The timed Factory
                // session owns UART, reporting and Factory-only operations.
                numeric::NumericProperties {
                    properties: p.properties,
                    radio_id: p.radio_id,
                    ble: p.ble,
                    poll_ms: p.poll_ms,
                    radio_info: numeric::RadioInfo::Clock,
                }
                .bind(self)
            }
        };
        let panel = self.panel();
        crate::wire::Product {
            model,
            panel,
            motor: self.resolved_drive(),
            supply: self.board.motor_supply(),
            outputs: self.outputs,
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

/// Rated life used by the hour counter and its whole-day projection.
pub const EXTENDED_FILTER_HOURS: u16 = 7000;

// Each registry entry is both a module declaration and a typed selector.
// A missing registration cannot leave a second selectable copy behind.
macro_rules! declarations {
    ($($name:ident => $module:ident,)*) => {
        $(#[cfg($module)] pub mod $module;)*
    };
}
crate::registry::products!(declarations);

#[path = "three_c.rs"]
pub mod three_c;
