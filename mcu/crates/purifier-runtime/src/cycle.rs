//! Control cycle for the five OLED profiles. The particle frame timestamp
//! reaches Controller::demand_for_frame in purifier-core/src/controller.rs.
//! Only a configured curve uses the minute mean in curve_run.rs. The
//! application passes the result in RPM to apps/purifier/src/motor.rs.
use crate::Inputs;
use crate::curve_run::CurveRun;
use crate::fresh_readings::{Readings, Sensors};
use core::num::NonZeroU32;
use link_service::{CurveOutput, HostLink};
use purifier_core::air::Fresh;
use purifier_core::profile::{AirSample, Rpm};
use purifier_core::{Controller, Instant, indicator};
use purifier_sensors::pm::CoarseIndex;

/// Thread-mode state. Only the board converts the final request to a timer value.
pub struct Cycle {
    sensors: Sensors,
    coarse: Fresh<CoarseIndex>,
    curve: CurveRun,
    motor_override: Option<(Rpm, u16)>,
    led_bands: indicator::Bands<2>,
}

/// Fresh measurements and a request in the same units as the product table.
pub struct Effects {
    /// None means stop.
    pub rpm: Option<Rpm>,
    /// Independent observations used by Auto.
    pub air: AirSample,
    /// Temperature in tenths of a degree and relative humidity in permille.
    pub th: Option<(i16, u16)>,
    /// PM silence timeout.
    pub pm_fault: bool,
    /// Climate silence timeout.
    pub th_fault: bool,
    /// Air quality indicator colour and PWM duty.
    pub led: Option<u8>,
    /// Duty in percent.
    pub duty: u8,
    /// Curve telemetry.
    pub curve_out: CurveOutput,
}

impl Cycle {
    /// Both particulate channels use the particulate sensor's expiry interval.
    #[must_use]
    pub fn new(now_ms: u64, pm_stale_ms: NonZeroU32, th_stale_ms: NonZeroU32) -> Self {
        Self {
            sensors: Sensors::new(pm_stale_ms, th_stale_ms),
            coarse: Fresh::new(pm_stale_ms),
            curve: CurveRun::new(now_ms),
            motor_override: None,
            led_bands: indicator::Bands::new(indicator::LED_THRESHOLDS),
        }
    }

    /// Earliest protocol or measurement transition.
    #[must_use]
    pub fn deadline(&self, now: Instant, link_deadline_ms: u64) -> u64 {
        let at = self.sensors.deadline(now, link_deadline_ms);
        let at = at.min(self.curve.mean_next_ms);
        let at = self
            .curve
            .layer
            .next_tick_ms()
            .map_or(at, |tick| at.min(tick));
        self.coarse
            .next_change(now)
            .map_or(at, |t| at.min(t.as_millis()))
    }

    /// Consume both mailboxes on every pass, including UART wakeups.
    pub fn step(
        &mut self,
        input: Inputs,
        coarse: Option<(u64, CoarseIndex)>,
        ctl: &mut Controller,
        link: &mut HostLink,
    ) -> Effects {
        let Readings {
            pm,
            th,
            pm_fault,
            th_fault,
        } = self.sensors.update(input);
        if let Some((at, value)) = coarse {
            self.coarse.update(Instant::from_millis(at), value);
        }
        let air = AirSample {
            pm25: pm,
            coarse: self
                .coarse
                .current(Instant::from_millis(input.now_ms))
                .map(|v| u16::from(v.get())),
        };
        let frame_ms = if input.pm_held {
            None
        } else {
            input.pm.map(|(at, _)| at).max(coarse.map(|(at, _)| at))
        };
        let stepped = ctl
            .demand_for_frame(input.now_ms, air, frame_ms)
            .map_or(0, Rpm::get);
        let floor = ctl.coarse_floor(air);
        let (demand, curve_out) = self.curve.step(input, ctl, link, stepped, floor);
        let rpm = self.request(input.nv_handed_over, demand, ctl, link);
        let (led, duty) = self.indicator(input.now_ms, pm, ctl, link);
        Effects {
            rpm,
            air,
            th,
            pm_fault,
            th_fault,
            curve_out,
            led,
            duty,
        }
    }

    /// The 3H's direct speed command lives until the next power or mode
    /// request. It cannot bypass the interlocks or pending memory read.
    fn request(
        &mut self,
        nv_handed_over: bool,
        demand: u16,
        ctl: &Controller,
        link: &mut HostLink,
    ) -> Option<Rpm> {
        if let Some((value, generation)) = link.take_motor_speed() {
            self.motor_override = u16::try_from(value)
                .ok()
                .and_then(Rpm::new)
                .map(|rpm| (rpm, generation));
        }
        if self
            .motor_override
            .is_some_and(|(_, generation)| generation != ctl.mode_gen())
        {
            self.motor_override = None;
        }
        if !nv_handed_over {
            return None;
        }
        let requested = Rpm::new(demand)?;
        Some(self.motor_override.map_or(requested, |(rpm, _)| rpm))
    }

    fn indicator(
        &mut self,
        now_ms: u64,
        pm: Option<u16>,
        ctl: &Controller,
        link: &HostLink,
    ) -> (Option<u8>, u8) {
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
        if link.update_progress().red() {
            (Some(indicator::RED), indicator::duty_percent(2))
        } else {
            (led, duty)
        }
    }
}
