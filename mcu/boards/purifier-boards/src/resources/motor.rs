//! Interrupt-owned motor, feedback counter, interlocks and deadline on OLED boards.
//! For the sampled-pin path see apps/purifier/src/motor/polled.rs.
//! `Motor::drive` passes the allowed RPM to `FanDrive::apply` (`crates/purifier-core/src/fan.rs`).
//! `drivers/fan/gated_timer.rs` owns the register writes and emergency stop.
use crate::board::ACTIVE_CONTACTS;
#[cfg(any(
    feature = "wiring-meb1",
    feature = "wiring-mb5",
    feature = "wiring-ac-m15-sc-b01"
))]
use crate::drivers::air_treatment;
use crate::drivers::{
    contacts::{EVENTS, Line},
    deadline, fan,
};
#[cfg(any(
    feature = "wiring-meb1",
    feature = "wiring-mb5",
    feature = "wiring-ac-m15-sc-b01"
))]
use embassy_stm32::gpio::{Level, Output};
use purifier_core::{Door, Drive, profile::Rpm};
use purifier_profiles::{boards::MotorSupply, motor::SwitchedOutputs};

// Validate the concrete pin driver against the physical topology.
const _: () = {
    let supply = crate::board::ACTIVE_TARGET.product().board.motor_supply();
    assert!(
        matches!(supply, MotorSupply::Sequenced) == cfg!(feature = "wiring-meb1"),
        "motor supply and release require the sequenced pin adapter",
    );
    assert!(
        matches!(supply, MotorSupply::Latched)
            == cfg!(any(
                feature = "wiring-mb5",
                feature = "wiring-ac-m15-sc-b01"
            )),
        "latched motor supply requires the rail pin adapter",
    );
};

/// Interrupt-task ownership of the drive, its safety inputs and its deadline.
pub struct Motor {
    pub(crate) fan: fan::FanOutput,
    pub(crate) previous_pulses: u32,
    pub(crate) deadline: crate::drivers::supervisor_timer::SupervisorTimer,
    #[cfg(any(
        feature = "wiring-meb1",
        feature = "wiring-mb5",
        feature = "wiring-ac-m15-sc-b01"
    ))]
    pub(crate) rail: Output<'static>,
    #[cfg(feature = "wiring-meb1")]
    pub(crate) release: Output<'static>,
    #[cfg(feature = "wiring-meb1")]
    pub(crate) supply: purifier_profiles::motor::Supply,
    pub(crate) _tach: Line,
    pub(crate) contact: Line,
    pub(crate) lid: Option<Line>,
}

impl Motor {
    /// Count only a completed refresh as evidence of supervisor progress.
    #[inline(never)]
    pub fn feed(&mut self) -> bool {
        if self.deadline.feed().is_ok() {
            return true;
        }
        deadline::missed();
        false
    }

    /// Wait for the next supervisor compare event.
    pub async fn wait(&mut self) {
        deadline::TICK.wait().await;
    }

    /// An opening latched by EXTI since the last supervisor sample.
    /// Looking at it leaves the event pending for [Self::interlocks].
    #[must_use]
    pub fn opening_pending() -> bool {
        EVENTS.inhibited()
    }

    /// Open contacts (primary: bit 0, upper lid: bit 1).
    /// Includes short opening pulses since the previous read.
    pub fn interlocks(&self) -> u8 {
        EVENTS.contacts(self.door_open(), self.lid_open())
    }

    /// Sequence the fitted rails around the same interlocked drive operation.
    /// Only actual drive can enable treatment, including after a late contact edge.
    pub fn apply(&mut self, rpm: Option<Rpm>, door: Door, outputs: SwitchedOutputs) -> Drive<Rpm> {
        #[cfg(not(feature = "wiring-meb1"))]
        let _ = door;
        #[cfg(not(any(
            feature = "wiring-meb1",
            feature = "wiring-mb5",
            feature = "wiring-ac-m15-sc-b01"
        )))]
        let _ = outputs;
        #[cfg(feature = "wiring-meb1")]
        let rpm = {
            let (rail, release, ready) = self.supply.step(
                embassy_time::Instant::now().as_millis(),
                rpm.is_some(),
                door == Door::Open,
            );
            if !rail || !release {
                self.drive(None);
            }
            self.motor(rail, release);
            rpm.filter(|_| ready)
        };
        #[cfg(any(feature = "wiring-mb5", feature = "wiring-ac-m15-sc-b01"))]
        if outputs.rail {
            self.rail(true);
        }
        let applied = self.drive(rpm);
        #[cfg(any(feature = "wiring-mb5", feature = "wiring-ac-m15-sc-b01"))]
        if applied == Drive::Stop && !outputs.rail {
            self.rail(false);
        }
        #[cfg(any(
            feature = "wiring-meb1",
            feature = "wiring-mb5",
            feature = "wiring-ac-m15-sc-b01"
        ))]
        {
            let running = matches!(applied, Drive::Run(_));
            self.air_treatment(running && outputs.ionizer, running && outputs.uv);
        }
        applied
    }

    /// Outputs of the 4 and 4 Pro beside the fan. The motor output goes low
    /// only behind the fan's own stop.
    #[cfg(any(feature = "wiring-mb5", feature = "wiring-ac-m15-sc-b01"))]
    pub fn rail(&mut self, rail: bool) {
        self.rail.set_level(Level::from(rail));
    }

    /// Supply and release of the motor. The clock comes later and goes first.
    #[cfg(feature = "wiring-meb1")]
    pub fn motor(&mut self, supply: bool, release: bool) {
        self.rail.set_level(Level::from(supply));
        self.release.set_level(Level::from(release));
    }

    /// Ionizer, or plasma and UV on Elite. An open contact, also one that was
    /// open since the last pass, keeps them off here too.
    #[cfg(any(
        feature = "wiring-meb1",
        feature = "wiring-mb5",
        feature = "wiring-ac-m15-sc-b01"
    ))]
    pub fn air_treatment(&mut self, ionizer_or_plasma: bool, uv: bool) {
        critical_section::with(|_| {
            let closed = !self.inhibited();
            air_treatment::set(ionizer_or_plasma && closed, uv && closed);
        });
    }

    fn door_open(&self) -> bool {
        ACTIVE_CONTACTS.door.is_open(self.contact.is_high())
    }

    fn lid_open(&self) -> bool {
        match (ACTIVE_CONTACTS.lid, &self.lid) {
            (Some(level), Some(line)) => level.is_open(line.is_high()),
            _ => false,
        }
    }

    fn inhibited(&self) -> bool {
        Self::opening_pending() || self.door_open() || self.lid_open()
    }

    /// Wrapping total of the feedback edges selected by the motor profile.
    pub fn pulses(&mut self) -> u32 {
        EVENTS.pulses()
    }

    /// Count edges since the last supervisor pass, also across counter wrap.
    pub fn pulse_delta(&mut self) -> u32 {
        let total = self.pulses();
        let delta = total.wrapping_sub(self.previous_pulses);
        self.previous_pulses = total;
        delta
    }

    /// Return the actual drive after the final contact and divider checks.
    /// The EXTI stop and the task must not interleave register writes.
    // Keep this boundary callable from the linked ELF register probe.
    #[inline(never)]
    pub fn drive(&mut self, rpm: Option<Rpm>) -> Drive<Rpm> {
        critical_section::with(|_| {
            let request = if self.inhibited() {
                Drive::Stop
            } else {
                rpm.map_or(Drive::Stop, Drive::Run)
            };
            let applied = self.fan.apply(request);
            // A new opening must not interleave with clearing the old stop.
            if matches!(applied, Drive::Run(_)) {
                crate::retained_state::note_drive_started();
            }
            applied
        })
    }
}
