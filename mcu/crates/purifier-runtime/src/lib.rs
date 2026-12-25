//! Thread-mode control independent of the Embassy executor, peripherals and persistent format.
#![no_std]
#![forbid(unsafe_code)]
use core::{
    future::Future,
    num::{NonZeroU16, NonZeroU32},
};
use embassy_futures::select::{Either3, Either4, select3, select4};
use link_service::{CurveOutput, Front, SupervisorLevels};
use purifier_core::{
    Controller, Instant, MotorParams, Pm25Mean, Pm25Tracker, air::Fresh, curve, demand_ramp,
    indicator, mean,
};

/// The winning wakeup. A UART win still requires draining the other mailboxes.
pub type Wake<U, P, T, E> = Either4<U, Either3<P, T, E>, (), ()>;

/// Select the UART, source queues, supervisor change or deadline in firmware polling order.
pub async fn wait<U, P, T, E>(
    uart: impl Future<Output = U>,
    pm: impl Future<Output = P>,
    climate: impl Future<Output = T>,
    effect: impl Future<Output = E>,
    supervisor: impl Future<Output = ()>,
    timer: impl Future<Output = ()>,
) -> Wake<U, P, T, E> {
    select4(uart, select3(pm, climate, effect), supervisor, timer).await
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

/// The one-minute mean and the curve, for both kinds of fan.
struct CurveRun {
    layer: demand_ramp::Layer,
    mean: Pm25Mean,
    mean_next_ms: u64,
}

impl CurveRun {
    const fn new(now_ms: u64) -> Self {
        Self {
            layer: demand_ramp::Layer::new(),
            mean: Pm25Mean::new(),
            mean_next_ms: now_ms.saturating_add(mean::TICK_MS),
        }
    }

    /// The demand in the unit of the board's table: the curve where it applies, else `stepped`.
    fn step(
        &mut self,
        input: Inputs,
        ctl: &mut Controller,
        link: &Front,
        stepped: u16,
        floor: u16,
    ) -> (u16, CurveOutput) {
        let now_ms = input.now_ms;
        if let Some((at_ms, value)) = input.pm {
            self.mean.reading(at_ms, value);
        }
        // One mean entry per second; a long gap starts the schedule again from now.
        if now_ms.saturating_sub(self.mean_next_ms) > 10 * mean::TICK_MS {
            self.mean_next_ms = now_ms;
        }
        while now_ms >= self.mean_next_ms {
            self.mean.tick(self.mean_next_ms);
            self.mean_next_ms = self.mean_next_ms.saturating_add(mean::TICK_MS);
        }
        let set = ctl.current_set();
        let pm25_avg_x10 = self.mean.mean_x10(now_ms);
        let out = self.layer.step(&demand_ramp::Inputs {
            now_ms,
            // Row 1, including a condition that came and went since the previous pass.
            inhibit: input.supervisor.inhibits(),
            off: ctl.take_power_dip(),
            update_hold: link.update_hold(),
            set,
            params: set.map_or(curve::CurveParams::AUTO_DEFAULT, |s| ctl.curve(s).params),
            active: ctl
                .anchor_y()
                .filter(|_| ctl.curve_active())
                .map(|y| demand_ramp::Active {
                    x: ctl.anchor_x(),
                    y,
                    auto_no_reading: ctl.auto_no_reading().unwrap_or(0),
                }),
            mean_x10: pm25_avg_x10,
            stepped,
            floor: if set == Some(curve::CurveSet::Auto) {
                floor
            } else {
                0
            },
        });
        let telemetry = CurveOutput {
            pm25_avg_x10,
            curve_target: out.curve_target,
            ramp_cmd: out.ramp_cmd,
        };
        (out.demand, telemetry)
    }
}

impl Supervisor {
    fn inhibits(self) -> bool {
        self.now.latched
            || self.now.door_open
            || self.now.stall_backoff
            || self.seen.latched
            || self.seen.door_open
            || self.seen.stall_backoff
    }
}

struct Sensors {
    tracker: Pm25Tracker,
    th_tracker: Fresh<(i16, u16)>,
    last: Option<u16>,
    th_last: Option<(i16, u16)>,
}

struct Readings {
    pm: Option<u16>,
    th: Option<(i16, u16)>,
    pm_fault: bool,
    th_fault: bool,
}

impl Sensors {
    fn new(pm_stale_ms: NonZeroU32, th_stale_ms: NonZeroU32) -> Self {
        Self {
            tracker: Pm25Tracker::new(pm_stale_ms),
            th_tracker: Fresh::new(th_stale_ms),
            last: None,
            th_last: None,
        }
    }

    fn deadline(&self, now: Instant, link_deadline_ms: u64) -> u64 {
        let stale = self.tracker.next_change(now).map(|t| t.as_millis());
        let th_stale = self.th_tracker.next_change(now).map(|t| t.as_millis());
        let stale = match (stale, th_stale) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        match stale {
            Some(at) => link_deadline_ms.min(at),
            None => link_deadline_ms,
        }
    }

    fn update(&mut self, input: Inputs) -> Readings {
        let Inputs {
            now_ms,
            pm: reading,
            climate,
            ..
        } = input;
        if let Some((at_ms, value)) = reading {
            self.tracker.update(Instant::from_millis(at_ms), value);
            self.last = Some(value);
        }
        if let Some((at_ms, value)) = climate {
            self.th_tracker.update(Instant::from_millis(at_ms), value);
            self.th_last = Some(value);
        }
        let th = self.th_tracker.current(Instant::from_millis(now_ms));
        let pm = self.tracker.current(Instant::from_millis(now_ms));

        Readings {
            pm,
            th,
            pm_fault: self.tracker.silent(Instant::from_millis(now_ms)),
            th_fault: self.th_tracker.silent(Instant::from_millis(now_ms)),
        }
    }
}

use purifier_core::profile::{AirSample, Rpm};
use purifier_sensors::pm::CoarseIndex;

/// Thread-mode state for nominal RPM products. The board converts only after
/// independent motor supervision. No integer Hz conversion or v17 overrides.
pub struct NominalCycle {
    sensors: Sensors,
    coarse: Fresh<CoarseIndex>,
    curve: CurveRun,
}

/// Fresh measurements and a request in the same units as the product table.
pub struct NominalEffects {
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
    /// Curve telemetry.
    pub curve_out: CurveOutput,
}

impl NominalCycle {
    /// Both particulate channels use the particulate sensor's expiry interval.
    #[must_use]
    pub fn new(pm_stale_ms: NonZeroU32, th_stale_ms: NonZeroU32) -> Self {
        Self {
            sensors: Sensors::new(pm_stale_ms, th_stale_ms),
            coarse: Fresh::new(pm_stale_ms),
            curve: CurveRun::new(0),
        }
    }

    /// Earliest protocol or measurement transition.
    #[must_use]
    pub fn deadline(&self, now: Instant, link_deadline_ms: u64) -> u64 {
        let at = self.sensors.deadline(now, link_deadline_ms);
        self.coarse
            .next_change(now)
            .map_or(at, |t| at.min(t.as_millis()))
    }

    /// Use the same mailbox and interlock contract as the cycle of the 3H.
    pub fn step(
        &mut self,
        input: Inputs,
        coarse: Option<(u64, CoarseIndex)>,
        ctl: &mut Controller,
        link: &Front,
    ) -> NominalEffects {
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
        let stepped = ctl.demand_rpm(input.now_ms, air).map_or(0, Rpm::get);
        let floor = ctl.coarse_floor(air);
        let (demand, curve_out) = self.curve.step(input, ctl, link, stepped, floor);
        let rpm = Rpm::new(demand).filter(|_| input.nv_handed_over);
        NominalEffects {
            rpm,
            air,
            th,
            pm_fault,
            th_fault,
            curve_out,
        }
    }
}
