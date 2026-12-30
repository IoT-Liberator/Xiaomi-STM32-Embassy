//! Sensor polling and motor supervision for the segment panels.
//! A full loop pass feeds the independent 20 ms SysTick cutoff and the
//! watchdog in runtime/segments/boot.rs. Loss of rotor feedback
//! is handled by the same Supervisor that governs the OLED motors.
use crate::{Appliance, DIRECT_FAVORITE_RPM, SegmentPanel};
use drv_pms::Driver;
use purifier_core::{
    Door, Drive, Fresh, Inputs, Instant, MotorParams, MotorParamsRaw, StallState, Supervisor,
    freshness::PM_STALE_MS, profile::Rpm,
};

/// Keep receive buffers and edge timestamps outside the radio's cloned state.
pub struct PolledInputs {
    /// The minute history belongs to the sampling loop. Cloning the ring
    /// in MIoT write and report snapshots would exhaust the 8 KiB SRAM.
    pub(super) curve: purifier_runtime::CurveRun,
    /// External slots share the RAM budget with the parser and remapped vectors.
    /// Keep it out of the three clones used by radio transactions.
    pub(super) air: external_air::SourceSet<3>,
    pub(super) air_session: link_service::AirSession,
    driver: Driver,
    /// None is idle. An empty pending slice awaits the final stop bit.
    tx: Option<&'static [u8]>,
    tx_since: u64,
    particles: Fresh<product_inputs::Sample>,
    motor: Option<Supervisor>,
    feedback_high: bool,
    next_wear_ms: u64,
}

impl PolledInputs {
    /// Seed the pin level before starting the timer so a high input is not a pulse.
    // Release the initializer storage before the first UART command.
    #[inline(never)]
    pub fn new(feedback_high: bool) -> Self {
        Self {
            curve: purifier_runtime::CurveRun::new(0),
            // No qualified GPIO recovery on these boards. PA8 is an enable.
            air: external_air::SourceSet::new(),
            air_session: link_service::AirSession::default(),
            driver: Driver::new(None),
            tx: None,
            tx_since: 0,
            particles: Fresh::new(PM_STALE_MS),
            motor: None,
            feedback_high,
            next_wear_ms: 0,
        }
    }

    /// Only a complete, validated reading renews the common particle lifetime.
    pub fn particles(&mut self, now_ms: u64, byte: Option<u8>) -> Option<(u64, u16)> {
        let now = Instant::from_millis(now_ms);
        if let Some(sample) = byte.and_then(|b| self.driver.push(now_ms, b)) {
            use external_air::Channel;
            for (channel, value) in [
                (Channel::Pm25, Some(sample.pm25)),
                (Channel::Pm1, sample.raw.physical_pm1()),
                (Channel::Pm10, sample.raw.physical_pm10()),
                (Channel::Coarse, sample.coarse.map(|v| u16::from(v.get()))),
            ] {
                self.air.local(
                    channel,
                    value.map(i32::from),
                    sample.at_ms,
                    PM_STALE_MS.get(),
                );
            }
            self.particles
                .update(now, product_inputs::Sample::from_measurement(sample));
        }
        self.particles
            .current_sample(now)
            .map(|(at, sample)| (at.as_millis(), sample.pm25))
    }

    /// Deliver every channel from the same frame and drop them together on expiry.
    pub fn sample_particles(
        &mut self,
        unit: &mut Appliance<SegmentPanel>,
        now: u64,
        byte: Option<u8>,
    ) {
        let fine = self.particles(now, byte);
        if unit.io.pm != fine || byte.is_some() {
            if unit.io.particles.kind != self.driver.kind().map(drv_pms::Kind::header)
                || (unit.io.pm.is_some() && fine.is_none())
            {
                unit.invalidate_particle_reports();
            }
            unit.io.pm = fine;
            let sample = self.particles.current(Instant::from_millis(now));
            unit.io.particles = crate::particle_fields(sample, Some(&self.driver));
            unit.io.coarse = sample.and_then(|s| s.coarse);
        }
    }

    /// Poll before RX so an answer already in RDR can follow completion on
    /// the same pass. TXE admits one byte, TC starts the response window.
    /// Both stages share the nonblocking 60 ms deadline for this command.
    pub fn particle_tx(
        &mut self,
        now: u64,
        send: impl FnOnce(u8) -> bool,
        complete: impl FnOnce() -> bool,
    ) {
        if self.tx.is_none() {
            self.tx = self.driver.poll(now).send;
            self.tx_since = now;
        }
        let Some(bytes) = self.tx else {
            return;
        };
        if now.saturating_sub(self.tx_since) >= 60 {
            self.tx = None;
            self.driver.transmitted(now, false);
        } else if let Some((&byte, remaining)) = bytes.split_first() {
            if send(byte) {
                self.tx = Some(remaining);
            }
        } else if complete() {
            self.tx = None;
            self.driver.transmitted(now, true);
        }
    }

    /// The UART reported a framing, noise, parity or overrun error.
    pub fn particle_error(&mut self) {
        self.driver.uart_error();
    }

    /// The Auto floor expires with the same frame as the fine reading.
    pub(super) fn coarse(&self, now_ms: u64) -> Option<u16> {
        self.particles
            .current(Instant::from_millis(now_ms))?
            .coarse
            .map(|index| u16::from(index.get()))
    }

    /// Sample before accepting key releases. A press spanning a fault cannot
    /// restart the rotor. Coasting edges still reach the radio RPM meter.
    #[inline(never)]
    pub fn drive_hz(&mut self, app: &mut Appliance<SegmentPanel>, now_ms: u64, high: bool) -> u16 {
        let tach_pulses = u32::from(!self.feedback_high && high);
        self.feedback_high = high;
        app.sample_feedback(now_ms, tach_pulses);
        let requested = app.clock_hz(now_ms, self);
        let motor = self.motor.get_or_insert_with(|| motor_supervisor(app));
        // Only a new local power press clears the application latch. Remote
        // writes cannot clear it, including writes during a contact opening.
        if !app.io.stalled && motor.output().stall == StallState::Latched {
            motor.clear_fault();
        }
        motor.request(requested);
        let door = if app.io.open {
            Door::Open
        } else {
            Door::Closed
        };
        let decision = motor.step(Instant::from_millis(now_ms), Inputs { door, tach_pulses });
        app.io.backoff = matches!(decision.stall, StallState::Backoff { .. });
        if decision.stall == StallState::Latched && !app.io.stalled {
            app.stall();
        }
        match decision.drive {
            Drive::Run(hz) => {
                if self.next_wear_ms == 0 {
                    self.next_wear_ms = now_ms + 1000;
                } else if now_ms >= self.next_wear_ms {
                    self.next_wear_ms += 1000;
                    let local = purifier_core::profile::AirSample {
                        pm25: app.io.pm.map(|(_, value)| value),
                        coarse: self.coarse(now_ms),
                    };
                    if let Some(wear) = purifier_core::filter::Wear::from_band(true, local.band()) {
                        app.io.usage.second(wear);
                    }
                }
                hz.get()
            }
            Drive::Stop => {
                self.next_wear_ms = 0;
                0
            }
        }
    }
}

/// Both timers take whole Hz. Direct RPM includes the full Favorite wire
/// range. Indexed boards use their calibrated endpoints for every mode.
fn motor_supervisor(app: &Appliance<SegmentPanel>) -> Supervisor {
    let (low, high) = if app.indexed() {
        let speeds = app.io.board.speeds;
        (speeds.sleep_rpm, speeds.auto_rpm[5])
    } else {
        (
            *DIRECT_FAVORITE_RPM.start() as u16,
            *DIRECT_FAVORITE_RPM.end() as u16,
        )
    };
    let minimum = low / Rpm::RPM_PER_HZ;
    let maximum = high / Rpm::RPM_PER_HZ;
    // The polled targets already latch with no retries on the first ms
    // beyond six seconds. Account for the entire run, including spin-up.
    let limits = MotorParamsRaw {
        spinup_grace_ms: 0,
        stall_window_ms: 6001,
        max_retries: 0,
        ..MotorParamsRaw::for_clock(minimum, maximum)
    };
    let mut motor = Supervisor::new(MotorParams::new(limits).ok());
    if app.motor_latched() {
        motor.latch();
    }
    motor
}
