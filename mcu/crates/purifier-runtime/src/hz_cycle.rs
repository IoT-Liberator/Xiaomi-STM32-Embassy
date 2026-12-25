//! The pass of the 3H, whose fan works in whole Hz: the speed, the air-quality light, and a motor
//! speed set directly by the host. The control task of `app-3h` calls it.
use crate::Inputs;
use crate::curve_run::CurveRun;
use crate::fresh_readings::{Readings, Sensors};
use core::num::{NonZeroU16, NonZeroU32};
use link_service::{CurveOutput, Front};
use purifier_core::{Controller, Instant, MotorParams, indicator};

/// Ordered outputs for the board adapter and link snapshot.
pub struct Effects {
    /// Requested clock, still subject to the independent supervisor.
    pub hz: u16,
    /// Fresh particle reading.
    pub pm: Option<u16>,
    /// Fresh temperature and humidity.
    pub th: Option<(i16, u16)>,
    /// PM sensor timed out.
    pub pm_fault: bool,
    /// Climate sensor timed out.
    pub th_fault: bool,
    /// Air quality indicator colour.
    pub led: Option<u8>,
    /// Air quality indicator duty percentage.
    pub duty: u8,
    /// Curve telemetry before the panel is processed.
    pub curve_out: CurveOutput,
}

/// Persistent thread-mode state for clock-driven fans.
pub struct Cycle {
    motor: Option<MotorParams>,
    rpm_per_hz: NonZeroU16,
    motor_override: Option<(u16, u16)>,
    sensors: Sensors,
    curve: CurveRun,
    led_bands: indicator::Bands<2>,
}
impl Cycle {
    /// Initialize once with the board's validated calibration and freshness limits.
    pub fn new(
        now_ms: u64,
        motor: Option<MotorParams>,
        rpm_per_hz: NonZeroU16,
        pm_stale_ms: NonZeroU32,
        th_stale_ms: NonZeroU32,
    ) -> Self {
        Self {
            motor,
            rpm_per_hz,
            motor_override: None,
            sensors: Sensors::new(pm_stale_ms, th_stale_ms),
            curve: CurveRun::new(now_ms),
            led_bands: indicator::Bands::new(indicator::LED_THRESHOLDS),
        }
    }

    /// Earliest protocol, curve, mean or expiry deadline.
    #[must_use]
    pub fn deadline(&self, now: Instant, link_deadline_ms: u64) -> u64 {
        let deadline = self
            .sensors
            .deadline(now, link_deadline_ms)
            .min(self.curve.mean_next_ms);
        self.curve
            .layer
            .next_tick_ms()
            .map_or(deadline, |at| deadline.min(at))
    }

    /// Consume both latest-value mailboxes on every pass, including UART wakeups.
    pub fn step(&mut self, input: Inputs, ctl: &mut Controller, link: &mut Front) -> Effects {
        let Inputs {
            now_ms,
            nv_handed_over,
            ..
        } = input;
        let Readings {
            pm,
            th,
            pm_fault,
            th_fault,
        } = self.sensors.update(input);
        let stepped = ctl.demand_hz(now_ms, pm);
        let (demand, curve_out) = self.curve.step(input, ctl, link, stepped, 0);
        if let Some(rpm) = link.take_motor_set() {
            self.motor_override = self.motor.map(|motor| {
                let hz = u16::try_from(rpm / u32::from(self.rpm_per_hz.get())).unwrap_or(u16::MAX);
                (hz.clamp(motor.min_run_hz(), motor.max_hz()), ctl.mode_gen())
            });
        }
        if self
            .motor_override
            .is_some_and(|(_, generation)| generation != ctl.mode_gen())
        {
            self.motor_override = None;
        }
        let hz = if !nv_handed_over {
            // The read-out is still pending: what the settings will be is not known yet.
            0
        } else if let Some((hz, _)) = self.motor_override.filter(|_| demand > 0) {
            hz
        } else {
            demand
        };

        let settings = ctl.settings();
        let led = if ctl.curve_active() {
            self.led_bands
                .update(indicator::indicator_input(&self.curve.mean, now_ms))
        } else {
            let [_, b1, b2, b3, b4, b5] = ctl.anchor_x();
            pm.map(|v| indicator::led(indicator::band(v, [b1, b2, b3, b4, b5])))
        };
        let duty = if settings.power {
            indicator::duty_percent(settings.brightness)
        } else {
            0
        };
        // A boot step of an update went backwards: red for the rest of that session,
        // whatever the power and brightness (MIIO `updating <percent>`).
        let (led, duty) = if link.update_progress().red() {
            (Some(indicator::RED), indicator::duty_percent(2))
        } else {
            (led, duty)
        };

        Effects {
            pm,
            th,
            hz,
            curve_out,
            led,
            duty,
            pm_fault,
            th_fault,
        }
    }
}
