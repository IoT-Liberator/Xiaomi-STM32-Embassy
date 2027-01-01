//! Interrupt-owned motor, feedback counter, interlocks and deadline.
//! See drivers/contacts/mod.rs for the contact lines and drivers/contacts/interrupts.rs
//! for their interrupt handlers. For polling see apps/purifier/src/motor/polled.rs.
//! `Motor::drive` passes the allowed RPM to `FanDrive::apply` (`crates/purifier-core/src/fan.rs`).
//! `drivers/fan/gated_timer.rs` owns the register writes and emergency stop.
use crate::board::ACTIVE_CONTACTS;
#[cfg(any(wired = "ionizer", wired = "plasma", wired = "uv"))]
use crate::drivers::air_treatment;
use crate::drivers::{
    contacts::{EVENTS, Line},
    deadline, fan,
};
#[cfg(wired = "rail")]
use embassy_stm32::gpio::{Level, Output};
use purifier_core::{Door, Drive, profile::Rpm};
use purifier_profiles::{boards::MotorSupply, motor::SwitchedOutputs};

// Validate the concrete pin driver against the physical topology.
const _: () = {
    let supply = crate::board::ACTIVE_TARGET.product().board.motor_supply();
    assert!(
        matches!(supply, MotorSupply::Sequenced) == cfg!(wired = "release"),
        "motor supply and release require the sequenced pin adapter",
    );
    assert!(
        matches!(supply, MotorSupply::Latched) == cfg!(all(wired = "rail", not(wired = "release"))),
        "latched motor supply requires the rail pin adapter",
    );
};

/// Interrupt-task ownership of the drive, its safety inputs and its deadline.
pub struct Motor {
    pub(crate) fan: fan::FanOutput,
    pub(crate) previous_pulses: u32,
    pub(crate) deadline: crate::drivers::supervisor_timer::SupervisorTimer,
    #[cfg(wired = "rail")]
    pub(crate) rail: Output<'static>,
    #[cfg(wired = "release")]
    pub(crate) release: Output<'static>,
    #[cfg(wired = "release")]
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
        #[cfg(not(wired = "release"))]
        let _ = door;
        #[cfg(not(any(
            all(wired = "rail", not(wired = "release")),
            any(wired = "ionizer", wired = "plasma", wired = "uv")
        )))]
        let _ = outputs;
        #[cfg(wired = "release")]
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
        #[cfg(all(wired = "rail", not(wired = "release")))]
        if outputs.rail {
            self.rail(true);
        }
        let applied = self.drive(rpm);
        #[cfg(all(wired = "rail", not(wired = "release")))]
        if applied == Drive::Stop && !outputs.rail {
            self.rail(false);
        }
        #[cfg(any(wired = "ionizer", wired = "plasma", wired = "uv"))]
        {
            let running = matches!(applied, Drive::Run(_));
            self.air_treatment(running && outputs.ionizer, running && outputs.uv);
        }
        applied
    }

    /// After the update stop has removed the waveform, turn off every
    /// fitted supply output. An unswitched motor needs no further action.
    #[cfg(update_receiver = "application")]
    pub fn disconnect_supply(&mut self) {
        #[cfg(wired = "release")]
        self.motor(false, false);
        #[cfg(all(wired = "rail", not(wired = "release")))]
        self.rail(false);
    }

    /// Drive the latched motor supply. Remove power after stopping the clock.
    #[cfg(all(wired = "rail", not(wired = "release")))]
    pub fn rail(&mut self, rail: bool) {
        self.rail.set_level(Level::from(rail));
    }

    /// Supply and release of the motor. The clock comes later and goes first.
    #[cfg(wired = "release")]
    pub fn motor(&mut self, supply: bool, release: bool) {
        self.rail.set_level(Level::from(supply));
        self.release.set_level(Level::from(release));
    }

    /// Drive the fitted treatment outputs only while all contacts are closed.
    /// A short opening latched since the last pass also keeps them off.
    #[cfg(any(wired = "ionizer", wired = "plasma", wired = "uv"))]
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
