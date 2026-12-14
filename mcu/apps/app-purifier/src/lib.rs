//! Nominal-RPM products. This module owns the same MIIO, control and
//! supervisor path on the host and in the four Embassy simulator ELFs.
#![no_std]
#![forbid(unsafe_code)]

use link_service::{Front, Identity, Motor, Snapshot};
use product_inputs::{Model, Particles, Reading, Sample};
use purifier_core::{
    Controller, Door, Drive, Instant, Mode, RpmMeter, Settings, StallState, Standstill,
    motor::{RpmLimits, RpmSupervisor, Safety},
    profile::Rpm,
};
use purifier_profiles::{motor, wire};
use purifier_runtime::{Inputs, NominalCycle, Supervisor};

/// Select controller, link and UI data together.
#[must_use]
pub const fn product(model: Model) -> &'static wire::Product {
    match model {
        Model::Meb1 => &wire::MEB1,
        Model::Mb5 => &wire::MB5,
        Model::Vb4 => &wire::VB4,
        Model::Za1 => &wire::ZA1,
    }
}

/// Electrical parameters remain separate from the speed tables.
#[must_use]
pub const fn motor(model: Model) -> motor::MotorProfile {
    match model {
        Model::Meb1 => motor::MEB1,
        Model::Mb5 => motor::MB5,
        Model::Vb4 => motor::VB4,
        Model::Za1 => motor::ZA1,
    }
}

/// Fallback in the absence of a recognised settings image.
pub const DEFAULTS: Settings = Settings {
    power: false,
    mode: Mode::Auto,
    fan_level: 1,
    favorite_level: 0,
    child_lock: false,
    buzzer: true,
    brightness: 2,
};

/// Result of a completed control pass.
pub struct Decision {
    /// Apply only this supervised speed to the timer.
    pub speed: Option<Rpm>,
    /// Sensor, interlock and motor telemetry for this pass.
    pub snapshot: Snapshot,
}

/// Single owner of the link, sensor freshness, nominal demand and motor safety.
pub struct Appliance {
    /// UART session and negotiated capabilities.
    pub link: Front,
    /// The panel and the UART both issue requests to this controller.
    pub ctl: Controller,
    model: Model,
    cycle: NominalCycle,
    pm: Particles,
    latest: Option<(u64, Sample)>,
    climate: Option<(u64, Reading)>,
    safety: RpmSupervisor,
    meter: RpmMeter,
    standstill: Standstill,
    rpm: Option<u16>,
    started: Option<u64>,
    previous_pulses: u32,
    powered: bool,
    settled: bool,
    tag_present: bool,
}

impl Appliance {
    /// Build a stopped controller. Motor timing values are simulation policy,
    /// pending per-board qualification. No settings have been applied yet.
    pub fn new(model: Model, identity: Identity, now: u64) -> Self {
        let p = product(model);
        let (link, ctl) = Front::for_product(identity, now, DEFAULTS, p).unwrap();
        let minimum = Rpm::new(p.speeds.sleep_rpm).unwrap();
        let maximum = Rpm::new(*p.speeds.auto_rpm.last().unwrap()).unwrap();
        let safety = RpmSupervisor::new(Some(RpmLimits {
            minimum,
            maximum,
            stall_threshold: minimum,
            spinup_grace_ms: 5000,
            stall_window_ms: 2000,
            retry_backoff_ms: 10000,
            max_retries: 2,
            healthy_reset_ms: 30000,
            min_change_interval_ms: 500,
        }))
        .unwrap();
        let stale = core::num::NonZeroU32::new(5000).unwrap();
        Self {
            link,
            ctl,
            model,
            cycle: NominalCycle::new(stale, stale),
            pm: Particles::new(model),
            latest: None,
            climate: None,
            safety,
            meter: RpmMeter::new(motor(model).pulses_per_rev),
            standstill: Standstill::new(1000),
            rpm: None,
            started: None,
            previous_pulses: 0,
            powered: false,
            settled: false,
            tag_present: false,
        }
    }

    /// Resolve storage exactly once, before enabling operator inputs.
    pub fn restore(&mut self, settings: Option<Settings>) {
        if self.settled {
            return;
        }
        if let Some(valid) =
            settings.and_then(|s| Controller::for_profile(s, product(self.model).speeds))
        {
            self.ctl = valid;
        }
        self.settled = true;
    }

    /// A responding reader alone does not establish that a tag is present.
    pub fn tag_present(&mut self, present: bool) {
        self.tag_present = present;
    }

    /// Process a complete or fragmented MIIO line.
    pub fn receive(&mut self, now: u64, bytes: &[u8]) {
        self.link.on_bytes(now, bytes, &mut self.ctl);
    }

    /// Timestamp at checksum completion, independently of host polling.
    pub fn particle_byte(&mut self, now: u64, byte: u8) {
        if let Some(value) = self.pm.push(byte) {
            self.latest = Some((now, value));
        }
    }

    /// A failed transaction leaves the previous sample to expire.
    pub fn climate(&mut self, now: u64, reading: Reading) {
        self.climate = Some((now, reading));
    }

    /// Apply a mask of open contacts and the cumulative falling-edge counter.
    pub fn step(&mut self, now_ms: u64, contacts: u8, total: u32) -> Decision {
        let now = Instant::from_millis(now_ms);
        let pulses = total.wrapping_sub(self.previous_pulses);
        self.previous_pulses = total;
        let mut supervisor = Supervisor::default();
        supervisor.now.door_open = contacts != 0;
        let reading = self.latest.take();
        let inputs = Inputs {
            now_ms,
            nv_handed_over: self.settled,
            supervisor,
            pm: reading.map(|(at, v)| (at, v.pm25)),
            climate: self
                .climate
                .take()
                .map(|(at, r)| (at, (r.temp_decic, r.rh_permille))),
        };
        let effect = self.cycle.step(
            inputs,
            reading.and_then(|(at, s)| s.coarse.map(|v| (at, v))),
            &mut self.ctl,
            &self.link,
        );
        let p = product(self.model).speeds;
        self.link.product.coarse = effect.air.coarse;
        self.link.product.band = p.band(effect.air).and_then(|b| u8::try_from(b).ok());
        let settings = self.ctl.settings();
        if settings.power && !self.powered {
            self.safety.clear_latch();
        }
        self.powered = settings.power;
        let mut requested = effect.rpm;
        if matches!(self.model, Model::Mb5 | Model::Vb4) && requested.is_some() {
            // The first half-second uses Favorite 0 on both boards. Only
            // maximum Favorite was observed with the no-tag restriction.
            if now_ms.saturating_sub(*self.started.get_or_insert(now_ms)) < 500 {
                requested = Rpm::new(p.sleep_rpm);
            } else if !self.tag_present
                && settings.mode == Mode::Favorite
                && usize::from(settings.favorite_level) + 1 == p.favorite_rpm.len()
            {
                requested = Rpm::new(600);
            }
        }
        self.safety.request_speed(requested);
        let result = self.safety.decide(
            now,
            purifier_core::Inputs {
                door: if contacts == 0 {
                    Door::Closed
                } else {
                    Door::Open
                },
                tach_pulses: pulses,
            },
        );
        let speed = match result.drive {
            Drive::Stop => {
                self.started = None;
                None
            }
            Drive::Run(rpm) => Some(rpm),
        };
        if let Some(rpm) = self.meter.add(now_ms, pulses) {
            self.rpm = Some(rpm);
        }
        let standstill = self.standstill.step(now, speed.is_some(), pulses);
        self.link.observe_standstill(now_ms, standstill);
        self.link.product.grille_open = contacts & 2 != 0;
        let snapshot = Snapshot {
            door_open: contacts & 1 != 0,
            stall_backoff: matches!(result.stall, StallState::Backoff { .. }),
            latched: result.stall == StallState::Latched,
            standstill,
            pm25: effect.air.pm25,
            pm_fault: effect.pm_fault,
            temp: effect.th.map(|t| t.0),
            rh: effect.th.map(|t| t.1),
            th_fault: effect.th_fault,
            motor: self.rpm.map(|rpm| Motor {
                rpm,
                target_rpm: speed.map_or(0, Rpm::get),
            }),
            ..Snapshot::default()
        };
        Decision { speed, snapshot }
    }
}
