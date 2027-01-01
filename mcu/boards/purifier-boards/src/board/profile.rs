//! Wiring data for the STM32F0 segment display controllers.

use purifier_profiles::segmented::ProtocolProfile;

pub use purifier_profiles::{boards::segment_pins::*, catalogue::KeyLayout};

/// Static application binding. Product data and electrical roles are selected independently.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BoardProfile {
    /// Behaviour of short and long presses.
    pub key_layout: KeyLayout,
    /// Highest accepted level of the fitted display.
    pub brightness_max: u8,
    /// Motor calibration, independent of the radio schedule and display wiring.
    pub speeds: &'static purifier_core::profile::SpeedProfile,
    /// The drive envelope can extend beyond the highest Auto speed.
    pub motor_limits: &'static purifier_core::motor::RpmLimits,
    /// Identity exchange and radio report schedule.
    pub protocol: &'static ProtocolProfile,
    /// Sparse records stored on this bus, independent of the radio map.
    pub storage: purifier_profiles::storage::SparseLayout,
    /// Electrical routes, kept together for board revision substitutions.
    pub pins: SegmentPins,
    /// Clocks used by the selected PCB and every register adapter.
    pub clocks: bus_config::Clocks,
}

impl BoardProfile {
    /// Resolve directly from the selected product, including its PCB routing.
    pub const fn bind(product: &purifier_profiles::Product) -> Self {
        use purifier_profiles::{
            boards::Routing,
            catalogue::{Equipment, Protocol, Ui},
        };
        let Routing::Segment(pins) = product.board.routing else {
            panic!("segment adapter requires register pin assignments")
        };
        let Ui::Segmented {
            keys: key_layout,
            brightness_max,
        } = product.ui
        else {
            panic!("segment adapter requires a key layout")
        };
        let Protocol::Numeric(protocol) = product.protocol else {
            panic!("segment adapter requires a numeric protocol profile")
        };
        let Equipment::Pulse { limits, storage } = product.equipment else {
            panic!("segment adapter requires a pulse drive and sparse records")
        };
        Self {
            key_layout,
            brightness_max,
            speeds: product.motor,
            motor_limits: limits,
            protocol,
            storage,
            pins: *pins,
            clocks: product.board.clocks,
        }
    }
}

/// Role of the primary OLED key interrupt. A dedicated controller is
/// acknowledged by its reader. Scanned panels latch a pulse until sampled.
#[derive(Clone, Copy, Eq, PartialEq, Debug)]
pub enum KeyLine {
    /// Controller with its own bus. Rear button sampling is independent.
    DedicatedInterrupt,
    /// Active-low interrupt serviced on the shared climate bus.
    SharedInterrupt,
    /// Active-low GPIO button.
    ActiveLow,
    /// Active-high GPIO button.
    ActiveHigh,
}

impl KeyLine {
    /// Whether an interrupt must be masked until a task rearms it.
    #[must_use]
    pub const fn rearm_after_read(self) -> bool {
        matches!(self, Self::DedicatedInterrupt)
    }

    /// Level or interrupt assertion between edges.
    #[must_use]
    pub const fn asserted(self, high: bool) -> bool {
        high == matches!(self, Self::ActiveHigh | Self::DedicatedInterrupt)
    }
}
