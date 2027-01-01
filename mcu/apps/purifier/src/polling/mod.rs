//! Sensor polling and motor supervision for the segment panels.
//! `demand_rpm` supplies timestamped readings to `Cycle::step` in
//! `mcu/crates/purifier-runtime/src/cycle.rs`. The motor adapter in `../motor/polled.rs`
//! uses this demand and sampled feedback. Local gesture timing and stall
//! acknowledgement live in `../segment_keys.rs`. A full foreground pass feeds
//! the 20 ms SysTick cutoff and independent watchdog in `../runtime/cooperative/boot.rs`.
#[path = "../motor/polled.rs"]
mod motor;
mod particles;
use crate::{Appliance, Numeric};
use drv_pms::Driver;
use purifier_core::fan::WholeHzClock;
use purifier_core::profile::Rpm;
use purifier_core::{
    Fresh,
    freshness::PM_STALE_MS,
    motor::{MotorLoop, RpmSupervisor},
};
use purifier_runtime::Inputs;

/// Keep receive buffers and edge timestamps outside the radio's cloned state.
pub struct Polling {
    /// The minute history belongs to the sampling loop. Cloning the ring
    /// in MIoT write and report snapshots would exhaust the 8 KiB SRAM.
    pub(super) cycle: purifier_runtime::Cycle,
    /// External slots share the RAM budget with the parser and remapped vectors.
    /// Keep it out of the three clones used by radio transactions.
    pub(super) air: external_air::SourceSet<3>,
    pub(super) air_session: link_service::AirSession,
    driver: Driver,
    /// None is idle. An empty pending slice awaits the final stop bit.
    tx: Option<&'static [u8]>,
    tx_since: u64,
    particles: Fresh<product_inputs::Sample>,
    motor: Option<MotorLoop<RpmSupervisor<WholeHzClock>>>,
    feedback_high: bool,
    wear: purifier_core::filter::WearClock,
}

impl Polling {
    /// Seed the pin level before starting the timer so a high input is not a pulse.
    // Release the initializer storage before the first UART command.
    #[inline(never)]
    pub fn new(feedback_high: bool) -> Self {
        Self {
            cycle: purifier_runtime::Cycle::new(0),
            // No qualified GPIO recovery on these boards. PA8 is an enable.
            air: external_air::SourceSet::new(),
            air_session: link_service::AirSession::default(),
            driver: Driver::new(None),
            tx: None,
            tx_since: 0,
            particles: Fresh::new(PM_STALE_MS),
            motor: None,
            feedback_high,
            wear: purifier_core::filter::WearClock::new(),
        }
    }
}

impl Appliance<Numeric> {
    /// Drive demand before the independent safety decision and timer conversion
    /// in [`Polling::drive_hz`]. The ramp advances even when neither radio
    /// telemetry nor tachometer readings are being refreshed.
    // Release the curve's working space before formatting a radio reply.
    #[inline(never)]
    pub fn demand_rpm(
        &mut self,
        now_ms: u64,
        inputs: &mut Polling,
        settings_resolved: bool,
    ) -> Option<Rpm> {
        let mut input = Inputs {
            now_ms,
            nv_handed_over: settings_resolved,
            pm: self.io.sensors.pm,
            ..Inputs::default()
        };
        input.supervisor.now.door_open = self.io.motor.open;
        input.supervisor.now.stall_backoff = self.io.motor.backoff;
        input.supervisor.now.latched = self.io.motor.stalled;
        let air = purifier_core::profile::AirSample {
            pm25: self.io.sensors.pm.map(|(_, value)| value),
            coarse: inputs.coarse(now_ms),
        };
        let sources = inputs.air_session.control_sources(
            now_ms < self.io.extension_until,
            false, // The numeric adapter has no MCU firmware-transfer receiver.
            Some(&mut inputs.air),
        );
        inputs
            .cycle
            .step(input, air, &mut self.ctl, sources, &mut self.io.demand)
    }
}

#[cfg(test)]
mod tests;
