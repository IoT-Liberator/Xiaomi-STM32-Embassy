//! Wiring data for the STM32F0 segment display controllers.

use purifier_profiles::numeric::ProtocolProfile;

pub use purifier_profiles::{boards::segment_pins::*, catalogue::KeyLayout};

/// Static application binding. Product data and electrical roles are selected independently.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BoardProfile {
    /// Behaviour of short and long presses.
    pub key_layout: KeyLayout,
    /// Highest accepted level of the fitted display.
    pub brightness_max: Option<u8>,
    /// Motor calibration, independent of the radio schedule and display wiring.
    pub speeds: &'static purifier_core::profile::SpeedProfile,
    /// The drive envelope can extend beyond the highest Auto speed.
    pub motor_limits: &'static purifier_core::motor::RpmLimits,
    /// Tachometer calibration in rising edges per revolution.
    pub pulses_per_rev: u32,
    /// Identity exchange and radio report schedule.
    pub protocol: &'static ProtocolProfile,
    /// Timing and rounding when the SHT4x is fitted.
    pub sht4x_conversion: purifier_profiles::sensors::Sht4xConversion,
    /// Rating and reporting precision of the installed filter.
    pub filter_lifetime: purifier_core::filter::Lifetime,
    /// Sparse records stored on this bus, independent of the radio map.
    pub storage: purifier_profiles::storage::SparseLayout,
    /// Electrical routes, kept together for board revision substitutions.
    pub pins: SegmentPins,
    /// Resources resolved jointly for inspection and the register adapter.
    pub resources: purifier_profiles::segment_resources::SegmentResources,
    /// Fixed gate waveform selected by the fitted speaker and product output.
    pub tone: purifier_profiles::tone::Note,
    /// Clocks used by the selected PCB and every register adapter.
    pub clocks: bus_config::Clocks,
}

impl BoardProfile {
    /// Panel transport exists only when the application declares a display.
    #[must_use]
    pub const fn display_bus(&self) -> Option<PanelBus> {
        if self.brightness_max.is_some() {
            self.pins.panel
        } else {
            None
        }
    }

    /// Resolve directly from the selected product, including its PCB routing.
    pub const fn bind(product: &purifier_profiles::Product) -> Self {
        use purifier_profiles::{
            boards::Routing,
            catalogue::{Inputs, Protocol, Storage, Ui},
            motor::Drive,
        };
        let Routing::Segment(pins) = product.board.routing else {
            panic!("segment adapter requires register pin assignments")
        };
        let Inputs::Pair(key_layout) = product.inputs else {
            panic!("scanner requires GPIO key roles")
        };
        let brightness_max = match product.ui {
            Ui::Segmented { brightness_max } => {
                assert!(
                    pins.panel.is_some(),
                    "segment display requires a routed panel bus"
                );
                Some(brightness_max)
            }
            Ui::None => None,
            Ui::Oled(_) => panic!("register adapter has no OLED frame transport"),
        };
        let Protocol::Numeric(purifier_profiles::numeric::Session::Factory(protocol)) =
            product.protocol
        else {
            panic!("register UART requires a numeric protocol profile")
        };
        let Drive::Pulse(pulse) = product.drive else {
            panic!("waveform generator requires a whole-Hz drive")
        };
        let Storage::Sparse(storage) = product.storage else {
            panic!("EEPROM record reader requires a sparse layout")
        };
        assert!(
            product.board.contacts.lid.is_none(),
            "segment adapter has no upper lid route"
        );
        let tone = product
            .gate_note()
            .expect("register speaker requires a fixed gate waveform");
        let Ok(resolved) = product.resolve_resources() else {
            panic!("segment resource resolution failed")
        };
        let Some(resources) = resolved.segment() else {
            panic!("segment adapter requires resolved cooperative resources")
        };
        Self {
            resources,
            key_layout,
            brightness_max,
            speeds: product.motor,
            motor_limits: pulse.limits,
            pulses_per_rev: pulse.pulses_per_rev,
            protocol,
            filter_lifetime: product.filter_lifetime,
            sht4x_conversion: product.sht4x_conversion,
            storage,
            pins: *pins,
            clocks: product.board.clocks,
            tone,
        }
    }
}

pub use purifier_profiles::boards::KeyLine;
