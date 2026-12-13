//! Thread-mode control independent of the Embassy executor, peripherals and persistent format.
#![no_std]
#![forbid(unsafe_code)]
use core::{
    future::Future,
    num::{NonZeroU16, NonZeroU32},
};
use embassy_futures::select::{Either4, select4};
use link_service::{CurveOutput, Front, SupervisorLevels};
use purifier_core::{
    Controller, Instant, MotorParams, Pm25Mean, Pm25Tracker, air::Fresh, curve, indicator, layer,
    mean,
};

/// The winning wakeup. A UART win still requires draining the other mailboxes.
pub type Wake<U, P, T, K, E> = Either4<U, Either4<P, T, K, E>, (), ()>;

/// Select the UART, source queues, supervisor change or deadline in firmware polling order.
pub async fn wait<U, P, T, K, E>(
    uart: impl Future<Output = U>,
    pm: impl Future<Output = P>,
    climate: impl Future<Output = T>,
    key: impl Future<Output = K>,
    effect: impl Future<Output = E>,
    supervisor: impl Future<Output = ()>,
    timer: impl Future<Output = ()>,
) -> Wake<U, P, T, K, E> {
    select4(uart, select4(pm, climate, key, effect), supervisor, timer).await
}

/// Atomically sampled supervisor conditions.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Supervisor {
    /// Levels now.
    pub now: SupervisorLevels,
    /// Edges since the previous sample, including short pulses.
    pub seen: SupervisorLevels,
}

/// Inputs after applying any newly restored settings and this pass's UART bytes.
#[derive(Default, Clone, Copy)]
pub struct Inputs {
    /// Monotonic time.
    pub now_ms: u64,
    /// Persistent settings are settled, including the absent-storage case.
    pub nv_handed_over: bool,
    /// Independent motor supervision.
    pub supervisor: Supervisor,
    /// Sample time and PM2.5.
    pub pm: Option<(u64, u16)>,
    /// Sample time, temperature in tenths of a degree and humidity in permille.
    pub climate: Option<(u64, (i16, u16))>,
}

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
    tracker: Pm25Tracker,
    th_tracker: Fresh<(i16, u16)>,
    last: Option<u16>,
    th_last: Option<(i16, u16)>,
    curve_layer: layer::Layer,
    pm_mean: Pm25Mean,
    mean_next_ms: u64,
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
            tracker: Pm25Tracker::new(pm_stale_ms),
            th_tracker: Fresh::new(th_stale_ms),
            last: None,
            th_last: None,
            curve_layer: layer::Layer::new(),
            pm_mean: Pm25Mean::new(),
            mean_next_ms: now_ms.saturating_add(mean::TICK_MS),
            led_bands: indicator::Bands::new(indicator::LED_THRESHOLDS),
        }
    }

    /// Earliest protocol, curve, mean or expiry deadline.
    #[must_use]
    pub fn deadline(&self, now: Instant, link_deadline_ms: u64) -> u64 {
        let stale = self.tracker.next_change(now).map(|t| t.as_millis());
        let th_stale = self.th_tracker.next_change(now).map(|t| t.as_millis());
        let stale = match (stale, th_stale) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        let deadline = match stale {
            Some(at) => link_deadline_ms.min(at),
            None => link_deadline_ms,
        }
        .min(self.mean_next_ms);
        self.curve_layer
            .next_tick_ms()
            .map_or(deadline, |at| deadline.min(at))
    }

    /// Consume both latest-value mailboxes on every pass, including UART wakeups.
    pub fn step(&mut self, input: Inputs, ctl: &mut Controller, link: &mut Front) -> Effects {
        let Inputs {
            now_ms,
            nv_handed_over,
            supervisor,
            pm: reading,
            climate,
        } = input;
        if let Some((at_ms, value)) = reading {
            self.tracker.update(Instant::from_millis(at_ms), value);
            self.pm_mean.reading(at_ms, value);
            self.last = Some(value);
        }
        if let Some((at_ms, value)) = climate {
            self.th_tracker.update(Instant::from_millis(at_ms), value);
            self.th_last = Some(value);
        }
        let th = if cfg!(feature = "mutant-th-stale-ignored") {
            self.th_last
        } else {
            self.th_tracker.current(Instant::from_millis(now_ms))
        };
        let pm = if cfg!(feature = "mutant-pm-stale-ignored") {
            self.last
        } else {
            self.tracker.current(Instant::from_millis(now_ms))
        };

        // One mean entry per second; a long gap starts the schedule again from now.
        if now_ms.saturating_sub(self.mean_next_ms) > 10 * mean::TICK_MS {
            self.mean_next_ms = now_ms;
        }
        while now_ms >= self.mean_next_ms {
            self.pm_mean.tick(self.mean_next_ms);
            self.mean_next_ms = self.mean_next_ms.saturating_add(mean::TICK_MS);
        }

        let legacy_hz = ctl.demand_hz(pm);
        let set = ctl.current_set();
        let pm25_avg_x10 = self.pm_mean.mean_x10(now_ms);
        let step = self.curve_layer.step(&layer::Inputs {
            now_ms,
            // Row 1, including a condition that came and went since the previous pass.
            inhibit: supervisor.now.latched
                || supervisor.now.door_open
                || supervisor.now.stall_backoff
                || supervisor.seen.latched
                || supervisor.seen.door_open
                || supervisor.seen.stall_backoff,
            off: ctl.take_power_dip(),
            update_hold: link.update_hold(),
            set,
            params: set.map_or(curve::CurveParams::AUTO_DEFAULT, |s| ctl.curve(s).params),
            active: ctl.anchor_y().map(|y| layer::Active {
                x: ctl.anchor_x(),
                y,
                auto_no_reading_hz: ctl.auto_no_reading_hz().unwrap_or(0),
            }),
            mean_x10: pm25_avg_x10,
            legacy_hz,
        });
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
        let hz = if !nv_handed_over && !cfg!(feature = "mutant-nv-demand-early") {
            // The read-out is still pending: what the settings will be is not known yet.
            0
        } else if cfg!(feature = "mutant-link-loss-stops-fan") && !link.extended() {
            0
        } else if let Some((hz, _)) = self.motor_override.filter(|_| step.demand_hz > 0) {
            hz
        } else {
            step.demand_hz
        };

        let curve_out = CurveOutput {
            pm25_avg_x10,
            curve_target: step.curve_target,
            ramp_cmd: step.ramp_cmd,
        };
        let settings = ctl.settings();
        let led = if ctl.curve_active() {
            self.led_bands
                .update(indicator::indicator_input(&self.pm_mean, now_ms))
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
            pm_fault: self.tracker.silent(Instant::from_millis(now_ms)),
            th_fault: self.th_tracker.silent(Instant::from_millis(now_ms)),
        }
    }
}
