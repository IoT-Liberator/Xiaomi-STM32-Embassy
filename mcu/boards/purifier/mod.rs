//! Physical assemblies. A provisional name identifies a wiring map while
//! the actual PCB marking remains unknown. Each assembly has its own pins.rs.
use crate::boot::ResetCircuit;
use crate::{
    memory::Reservations,
    sensors::{Climate, GasPort},
};
use appliance::Evidence;
use bus_config::{Buses, Clocks, Oscillator};
use processors::Processor;

/// The same processor description can model more than one board.
/// Markings and the compatible HAL are deliberately separate.
pub struct Board {
    /// Stable assembly identifier. A provisional key names routing, not a PCB marking.
    pub key: &'static str,
    /// Printed identifier or a provisional routing name.
    pub id: &'static str,
    /// PCB revision, independent of any firmware version.
    pub revision: Evidence<&'static str>,
    /// Observed or inferred part marking on the MCU.
    pub marking: Evidence<&'static str>,
    /// Physical route to the selected pins.rs.
    pub routing: Routing,
    /// Silicon features and limits.
    pub processor: &'static Processor,
    /// Resolved clock tree for this assembly.
    pub clocks: Clocks,
    /// Attached devices and shared electrical limits.
    pub buses: Buses,
    /// SRAM owned by startup or peripherals outside normal linker sections.
    pub reservations: Reservations,
    /// Reset flags and retention across loss of main power.
    pub reset: ResetCircuit,
    /// Climate acquisition and conversion, if fitted.
    pub climate: Option<Climate>,
    /// Gas sensor population and probing policy.
    pub gas: Option<GasPort>,
    /// Whether to probe the alternate contactless reader.
    pub alternate_reader: bool,
    /// Qualified recovery pulse. Absent where no such action is known.
    pub particle_recovery_ms: Option<u16>,
}

/// The HAL requires typed pin handles. The register adapter consumes pin numbers.
#[derive(Clone, Copy)]
pub enum Routing {
    /// Assembly binding for the typed peripheral adapter.
    Hal(crate::Hardware),
    /// Pins for the two-wire or three-wire segment panel assembly.
    Segment(&'static segment_pins::SegmentPins),
}

impl Routing {
    /// The register startup masks peripheral interrupts and directs every
    /// unexpected IRQ to the motor cutoff. The HAL binds individual handlers.
    pub const fn traps_external_irqs(self) -> bool {
        matches!(self, Self::Segment(_))
    }
}

impl Board {
    /// Select the physical pin map when instantiating the HAL adapter.
    pub const fn hardware(&self) -> crate::Hardware {
        match self.routing {
            Routing::Hal(hardware) => hardware,
            Routing::Segment(_) => panic!("register pin map cannot supply HAL pin handles"),
        }
    }
}

#[cfg(any(not(target_arch = "arm"), feature = "wiring-ac-m6-b01"))]
mod ac_m6_b01;
pub mod segment_pins;
#[cfg(any(
    not(target_arch = "arm"),
    feature = "wiring-mb4",
    feature = "wiring-mb4a"
))]
mod three_c;
#[cfg(any(
    not(target_arch = "arm"),
    feature = "wiring-mb4",
    feature = "wiring-mb4a"
))]
mod three_c_pins;
#[cfg(any(not(target_arch = "arm"), feature = "wiring-ac-m6-b01"))]
pub use ac_m6_b01::AC_M6_B01;
#[cfg(any(not(target_arch = "arm"), feature = "wiring-meb1"))]
mod meb1_board;
#[cfg(any(not(target_arch = "arm"), feature = "wiring-meb1"))]
pub use meb1_board::MEB1_BOARD;
#[cfg(any(not(target_arch = "arm"), feature = "wiring-mb5"))]
mod mb5_board;
#[cfg(any(not(target_arch = "arm"), feature = "wiring-mb5"))]
pub use mb5_board::MB5_BOARD;
#[cfg(any(not(target_arch = "arm"), feature = "wiring-ac-m15-sc-b01"))]
mod ac_m15_sc_b01;
#[cfg(any(not(target_arch = "arm"), feature = "wiring-ac-m15-sc-b01"))]
pub use ac_m15_sc_b01::AC_M15_SC_B01;
#[cfg(any(not(target_arch = "arm"), feature = "wiring-za1"))]
mod za1_board;
#[cfg(any(not(target_arch = "arm"), feature = "wiring-za1"))]
pub use za1_board::ZA1_BOARD;
#[cfg(any(not(target_arch = "arm"), feature = "wiring-mb4"))]
mod mb4_board;
#[cfg(any(not(target_arch = "arm"), feature = "wiring-mb4"))]
pub use mb4_board::MB4_BOARD;
#[cfg(any(not(target_arch = "arm"), feature = "wiring-mb4a"))]
mod mb4a_board;
#[cfg(any(not(target_arch = "arm"), feature = "wiring-mb4a"))]
pub use mb4a_board::MB4A_BOARD;
#[cfg(any(not(target_arch = "arm"), feature = "wiring-rmb1"))]
mod rmb1_board;
#[cfg(any(not(target_arch = "arm"), feature = "wiring-rmb1"))]
pub use rmb1_board::RMB1_BOARD;
