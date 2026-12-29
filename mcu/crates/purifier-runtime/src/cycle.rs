//! OLED sensor freshness, speed request and link effects.
//! `CurveRun::step_with_sources` in `curve_run.rs` combines the local PM mean
//! and coarse floor with gas and bound readings before the ramp. `request`
//! resolves a direct speed command. The OLED control task publishes the
//! resulting RPM to the motor task in `apps/purifier/src/motor.rs`.
use crate::Inputs;
use crate::curve_run::CurveRun;
use crate::fresh_readings::{Readings, Sensors};
use core::num::NonZeroU32;
use drv_pms::CoarseIndex;
use external_air::Channel;
use link_service::{CurveOutput, HostLink};
use purifier_core::profile::{AirSample, Rpm};
use purifier_core::{Controller, CurveSet, Fresh, Instant, indicator};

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
    /// Local air quality band 0..=5 for board-specific light outputs.
    pub air_band: Option<u8>,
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
        let at = self
            .sensors
            .deadline(now, link_deadline_ms)
            .min(self.curve.deadline());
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
        if !input.pm_held {
            if let Some((at, value)) = coarse {
                self.coarse.update(Instant::from_millis(at), value);
            } else if input.pm.is_some() {
                self.coarse.clear();
            }
        }
        let air = AirSample {
            pm25: pm,
            coarse: self
                .coarse
                .current(Instant::from_millis(input.now_ms))
                .map(|v| u16::from(v.get())),
        };
        // Preserve the timestamp of the last real measurement. A retained
        // radio value has no effect on the sources or their lifetimes.
        if !input.pm_held
            && let Some((at_ms, value)) = input.pm
            && let Some(sources) = link.air.as_mut()
        {
            let ttl = purifier_core::freshness::PM_STALE_MS.get();
            sources.local(Channel::Pm25, Some(i32::from(value)), at_ms, ttl);
            sources.local(
                Channel::Coarse,
                coarse.map(|(_, index)| i32::from(index.get())),
                coarse.map_or(at_ms, |(at, _)| at),
                ttl,
            );
        }
        let (demand, curve_out) =
            self.curve
                .step_with_sources(input, air, ctl, link.update_hold(), link.air.as_mut());
        let rpm = self.request(demand, ctl, link);
        let air_band = self.air_band(input.now_ms, pm, ctl).max(
            purifier_core::profile::coarse_band(air.coarse).and_then(|b| u8::try_from(b).ok()),
        );
        let (led, duty) = Self::indicator(air_band, ctl, link);
        Effects {
            rpm,
            air,
            th,
            pm_fault,
            th_fault,
            curve_out,
            air_band,
            led,
            duty,
        }
    }

    /// The 3H's direct speed command lives until the next power or mode
    /// request. It cannot bypass the interlocks or pending memory read.
    fn request(
        &mut self,
        demand: Option<Rpm>,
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
        let requested = demand?;
        Some(self.motor_override.map_or(requested, |(rpm, _)| rpm))
    }

    fn air_band(&mut self, now_ms: u64, pm: Option<u16>, ctl: &Controller) -> Option<u8> {
        let customized = ctl.curve(CurveSet::Auto).rev != 0 || ctl.curve(CurveSet::Sleep).rev != 0;
        if ctl.curve_ready() && customized {
            // Use the first hardware band in each of the three hysteretic bands.
            self.led_bands
                .update(indicator::indicator_input(&self.curve.mean, now_ms))
                .map(|band| band * 2)
        } else {
            pm.map(|value| indicator::band(value, indicator::AIR_QUALITY_PM25_LIMITS))
        }
    }

    fn indicator(air_band: Option<u8>, ctl: &Controller, link: &HostLink) -> (Option<u8>, u8) {
        let settings = ctl.settings();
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
            (air_band.map(indicator::led), duty)
        }
    }
}
