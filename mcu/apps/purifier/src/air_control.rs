//! OLED air inputs and the control decision for one pass.
//!
//! The particle receiver queues bytes with their acquisition time. The
//! application retains the latest frame for local reporting and passes
//! each new sample to the shared cycle once. The control task publishes
//! the resulting demand. Only the motor supervisor may enable the drive.
//! For polled panels see `polled_inputs.rs`, which feeds the same Cycle.
use super::{
    Appliance, Decision, Feedback, Outputs, ParticleFrame, ParticleSnapshot, particle_fields,
};
use link_service::{MotorSpeeds, Snapshot};
use product_inputs::{Reading, Sample};
use purifier_core::profile::Rpm;
use purifier_runtime::Inputs;

impl Appliance {
    /// One batch from the particle UART, stamped before the receiver queues it.
    pub fn particle_batch(&mut self, at_ms: u64, bytes: &[u8]) {
        let Some(sensor) = &mut self.io.link.particles else {
            return;
        };
        if let Some(frame) = sensor.receive(at_ms, bytes) {
            // Compatibility words may carry a quantity other than physical mass.
            if let Some(air) = self.io.link.air.as_mut() {
                let ttl = purifier_core::freshness::PM_STALE_MS.get();
                air.local(
                    external_air::Channel::Pm1,
                    frame.raw.physical_pm1().map(i32::from),
                    frame.at_ms,
                    ttl,
                );
                air.local(
                    external_air::Channel::Pm10,
                    frame.raw.physical_pm10().map(i32::from),
                    frame.at_ms,
                    ttl,
                );
            }
            let sample = Sample::from_measurement(frame);
            self.io.latest = Some(ParticleFrame {
                at_ms: frame.at_ms,
                raw_pm25: frame.raw.pm25(),
                sample,
            });
            self.io.unread_frame = true;
        }
    }

    // Identity can change between frames, including a re-identification
    // request followed by silence. Never retain a second copy of the serial.
    fn particle_metadata(&self) -> link_service::Particles {
        let sample = self.io.latest.map(|v| v.sample);
        let driver = self
            .io
            .link
            .particles
            .as_ref()
            .map(particle_diagnostics::Monitor::driver);
        particle_fields(sample, driver)
    }

    /// Byte-at-a-time transport for host replays.
    pub fn particle_byte(&mut self, at_ms: u64, byte: u8) {
        self.particle_batch(at_ms, &[byte]);
    }

    /// Report discontinuity in a host replay.
    pub fn particle_uart_error(&mut self) {
        self.particle_gap(0, 0);
    }

    /// A reported loss invalidates partial frames only.
    pub fn particle_gap(&mut self, at: u64, lost: u32) {
        if let Some(sensor) = &mut self.io.link.particles {
            sensor.error(at, lost);
        }
    }

    /// Wait for a complete write before the next question or a power transition.
    pub fn particle_transmitted(&mut self, at: u64, ok: bool) {
        if let Some(sensor) = &mut self.io.link.particles {
            sensor.transmitted(at, ok);
        }
    }

    /// Advance the sole sensor session even during radio silence.
    pub fn particle_action(&mut self, now: u64, scheduled: bool) -> particle_diagnostics::Action {
        let updating = self.io.link.update_hold();
        self.io
            .link
            .particles
            .as_mut()
            .expect("OLED particle port")
            .poll(now, scheduled, updating)
    }

    /// Consume each new measurement once, retaining its original timestamp.
    pub fn particle_snapshot(&mut self) -> ParticleSnapshot {
        let new = self.io.take_particle_frame();
        ParticleSnapshot {
            raw_pm25: self.io.latest.map(|v| v.raw_pm25),
            fine: new.map(|v| (v.at_ms, v.sample.pm25)),
            coarse: new.and_then(|v| v.sample.coarse),
            display_pm10: self.io.latest.and_then(|v| v.sample.display_pm10),
            extra: self.particle_metadata(),
        }
    }

    /// A failed transaction leaves the previous sample to expire.
    pub fn climate(&mut self, now: u64, reading: Reading) {
        self.io.climate = Some((now, reading));
    }

    /// Consume pending sensor readings and apply the motor executor's feedback.
    /// The schedule in outputs/particles.rs gates reporting during wake-up.
    /// Only actual frames advance the tracker in purifier-runtime/src/fresh_readings.rs.
    pub fn control(&mut self, now_ms: u64, contacts: u8, feedback: Feedback) -> Decision {
        let mut supervisor = feedback.supervisor;
        supervisor.now.door_open = contacts != 0;
        if self.io.settled && !self.io.ports().contact_debounced_by_motor {
            self.contacts(contacts);
        }
        let set = self.ctl.settings();
        let scheduled = self.io.sensor.step(
            now_ms,
            self.io.settled && set.power && !self.io.latched,
            set.brightness > 0,
        );
        let line = self.particle_action(now_ms, scheduled);
        let sensor = line.enabled;
        let frame = self.io.take_particle_frame();
        // Keep the radio's last PM2.5 until the power schedule expects a new
        // frame. pm_held keeps this reporting value out of the Auto mean and
        // leaves the coarse index on its own expiry. Physical PM10 on the OLED
        // also expires from the frame timestamp in ParticleFrame::fresh.
        let retained_pm25 =
            frame.is_none() && !self.io.sensor.awaited(now_ms) && self.io.latest.is_some();
        let inputs = Inputs {
            now_ms,
            nv_handed_over: self.io.settled,
            supervisor,
            pm: if retained_pm25 {
                self.io.latest.map(|last| (last.at_ms, last.sample.pm25))
            } else {
                frame.map(|f| (f.at_ms, f.sample.pm25))
            },
            pm_held: retained_pm25,
            climate: self
                .io
                .climate
                .take()
                .map(|(at, r)| (at, (r.temp_decic, r.rh_permille))),
        };
        let effect = self.step_with_coarse(inputs, frame.and_then(|f| f.sample.coarse));
        let speed = feedback.applied;
        let local_air = purifier_core::profile::AirSample {
            pm25: self
                .io
                .latest
                .filter(|v| v.fresh(now_ms))
                .map(|v| v.sample.pm25),
            coarse: effect.air.coarse,
        };
        self.io.link.observe_standstill(feedback.stopped);
        self.io.latched = supervisor.now.latched;
        let (requested, mut outputs) = if self.io.ports().dedicated_output_tasks {
            // The filter account, keys and lamps have independent consumers.
            (effect.rpm, Outputs::default())
        } else {
            self.panel_outputs(now_ms, contacts, speed, local_air, &effect)
        };
        outputs.sensor = sensor;
        outputs.ask = line.write;
        let snapshot = Snapshot {
            door_open: contacts & 1 != 0,
            stall_backoff: supervisor.now.stall_backoff,
            latched: supervisor.now.latched,
            pm25: effect.air.pm25,
            raw_pm25: self.io.latest.map(|v| v.raw_pm25),
            display_pm10: self
                .io
                .latest
                .filter(|f| f.fresh(now_ms))
                .and_then(|f| f.sample.display_pm10),
            pm_fault: effect.pm_fault && (self.io.sensor.awaited(now_ms) || self.io.sensor.dead()),
            filter: if self.io.ports().dedicated_output_tasks {
                None
            } else {
                self.io.filter.life()
            },
            temp: effect.th.map(|t| t.0),
            rh: effect.th.map(|t| t.1),
            th_fault: effect.th_fault,
            curve: Some(link_service::curve_state(&self.ctl, effect.curve_out)),
            nvm_fault: self.io.storage_fault,
            particles: if self.io.latest.is_some_and(|f| f.fresh(now_ms)) {
                self.particle_metadata()
            } else {
                self.particle_metadata().stale()
            },
            motor: feedback.measured.map(|rpm| MotorSpeeds {
                rpm,
                target_rpm: speed.map_or(0, Rpm::get),
            }),
            ..Snapshot::default()
        };
        Decision {
            speed: requested,
            indicator: (effect.led, effect.duty),
            local_air,
            snapshot,
            outputs,
        }
    }

    /// Advance the controller and expose only the current frame's fresh index.
    fn step_with_coarse(
        &mut self,
        inputs: Inputs,
        coarse: Option<drv_pms::CoarseIndex>,
    ) -> purifier_runtime::Effects {
        // Climate accompanies local readings without raising fan demand.
        if let (Some(air), Some((at, (temp, rh)))) = (&mut self.io.link.air, inputs.climate) {
            let ttl = purifier_core::freshness::TH_STALE_MS.get();
            air.local(
                external_air::Channel::Temperature,
                Some(i32::from(temp)),
                at,
                ttl,
            );
            air.local(
                external_air::Channel::Humidity,
                Some(i32::from(rh)),
                at,
                ttl,
            );
        }
        let coarse = inputs.pm.zip(coarse).map(|((at, _), index)| (at, index));
        let effect = self
            .io
            .cycle
            .step(inputs, coarse, &mut self.ctl, &mut self.io.link);
        self.io.link.model_state.coarse = effect.air.coarse;
        effect
    }
}
