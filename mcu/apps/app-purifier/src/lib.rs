//! Nominal-RPM products. This module owns the same MIIO, control and
//! supervisor path on the host and in the four images.
#![no_std]
#![forbid(unsafe_code)]

mod four;
pub use four::Outputs;
use four::{Filter, SensorPower, light};
use link_service::{Front, Identity, Motor, Snapshot};
use product_inputs::{Model, Particles, Reading, Sample};
use purifier_core::{
    Controller, Door, Drive, Instant, Mode, RpmMeter, Settings, StallState, Standstill,
    motor::{RpmLimits, RpmSupervisor, Safety},
    profile::Rpm,
};
use purifier_profiles::{motor, tone::Tone, wire};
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
    /// The other outputs, on the 4 and 4 Pro.
    pub outputs: Outputs,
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
    sensor: SensorPower,
    held: Option<Sample>,
    /// Values beside PM2.5 of the latest frame.
    extra: link_service::Particles,
    storage_fault: bool,
    filter: Filter,
    rescan: bool,
    /// The open contact was reported: switch off in this pass.
    shut: bool,
    rail: bool,
    contacts: u8,
    before: Option<Settings>,
    held_for_update: bool,
    next_second: u64,
}

impl Appliance {
    /// Build a stopped controller. Motor timing values are our choice,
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
            sensor: SensorPower::new(now),
            held: None,
            extra: link_service::Particles::default(),
            storage_fault: false,
            filter: Filter::default(),
            rescan: false,
            shut: false,
            rail: true,
            contacts: 0,
            before: None,
            held_for_update: false,
            next_second: 0,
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

    /// The settings memory cannot be read or holds nothing this board knows.
    pub fn storage_failed(&mut self) {
        self.storage_fault = true;
    }

    /// A responding reader alone does not establish that a tag is present.
    pub fn tag_present(&mut self, present: bool) {
        self.tag_present = present;
    }

    const fn four(&self) -> bool {
        matches!(self.model, Model::Mb5 | Model::Vb4)
    }

    /// The use on a tag that took the password. True: write [`Self::filter_use`]
    /// to it.
    pub fn tag_read(&mut self, uid: [u8; 7], use_s: u32) -> bool {
        self.tag_present = true;
        self.filter.read(uid, use_s)
    }

    /// Whether the tag's pages 4 to 7 still have to be read.
    #[must_use]
    pub fn tag_unnamed(&self) -> bool {
        self.filter.tag().is_some_and(|tag| tag.pages.is_none())
    }

    /// Pages 4 to 7 of the tag that was read last.
    pub fn tag_pages(&mut self, pages: [u8; 16]) {
        self.filter.describe(pages);
    }

    /// No tag, or none that can be read.
    pub fn tag_missing(&mut self) {
        self.tag_present = false;
        self.filter.lost();
    }

    /// Weighted use of the filter in seconds.
    #[must_use]
    pub fn filter_use(&self) -> u32 {
        self.filter.use_s()
    }

    /// A scan of a known tag has ended, well or not. The next is due after the
    /// usual time.
    pub fn tag_written(&mut self) {
        self.filter.written();
    }

    /// The tag has to be read now: a door was closed, or its use is behind.
    pub fn take_scan(&mut self) -> bool {
        core::mem::take(&mut self.rescan) || self.filter.write_due()
    }

    /// Whether a tag was read since a door was last open.
    #[must_use]
    pub fn tag_known(&self) -> bool {
        self.filter.known()
    }

    /// An open door or lid switches the unit off, once the link has seen it
    /// open while on. Closing it changes nothing.
    fn contacts(&mut self, contacts: u8) {
        self.link.product.power_refused = contacts != 0;
        if contacts == 0 {
            if self.contacts != 0 {
                self.filter.forget();
                self.tag_present = false;
                self.rescan = true;
            }
            self.shut = false;
        } else if self.ctl.settings().power {
            if self.shut || !self.before.is_some_and(|s| s.power) {
                self.shut = false;
                if contacts & 2 != 0 {
                    self.rail = false;
                }
                let _ = self.ctl.apply(purifier_core::Request::SetPower(false));
            } else {
                self.shut = true;
            }
        }
    }

    /// The tone for what has changed since the last pass.
    fn tone(&mut self, contacts: u8) -> Option<Tone> {
        let now = self.ctl.settings();
        let opened = contacts & !self.contacts != 0;
        let closed = contacts == 0 && self.contacts != 0;
        let update = self.link.update_hold();
        let offered = update && !self.held_for_update;
        self.held_for_update = update;
        let Some(before) = self.before.replace(now) else {
            return now
                .buzzer
                .then_some(if now.power { Tone::Up } else { Tone::Down });
        };
        if now.child_lock != before.child_lock {
            return Some(Tone::Lock);
        }
        if !now.buzzer {
            return None;
        }
        if offered {
            Some(Tone::Update)
        } else if update {
            None
        } else if now.power != before.power {
            Some(if now.power { Tone::Up } else { Tone::Down })
        } else if opened && !now.power {
            Some(Tone::Down)
        } else if closed {
            Some(Tone::Closed)
        } else if (now.mode, now.fan_level, now.favorite_level, now.brightness)
            != (
                before.mode,
                before.fan_level,
                before.favorite_level,
                before.brightness,
            )
        {
            Some(Tone::Key)
        } else {
            None
        }
    }

    /// Process a complete or fragmented MIIO line.
    pub fn receive(&mut self, now: u64, bytes: &[u8]) {
        self.link.on_bytes(now, bytes, &mut self.ctl);
    }

    /// Timestamp at checksum completion, independently of host polling.
    pub fn particle_byte(&mut self, now: u64, byte: u8) {
        if let Some(value) = self.pm.push(byte) {
            self.extra = link_service::Particles {
                pm1: value.pm1,
                pm10: value.pm10,
                fan: value.fan,
                ..self.extra
            };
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
        if self.four() && self.settled {
            self.contacts(contacts);
        }
        let set = self.ctl.settings();
        let line = self.pm.line(now_ms);
        let sensor = self.four()
            && line
                .hold
                .unwrap_or(self.sensor.step(now_ms, set.power, set.brightness > 0));
        self.extra.serial = self.pm.serial();
        self.extra.kind = self.pm.kind().map(drv_pms::Kind::header);
        let mut reading = self.latest.take();
        if self.four() {
            if let Some((_, sample)) = reading {
                self.held = Some(sample);
                self.sensor.frame();
            } else if self.sensor.dead() {
                self.held = None;
            } else if !self.sensor.awaited(now_ms) {
                // Asleep, or just awake: the last reading stands.
                reading = self.held.map(|sample| (now_ms, sample));
            }
        }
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
        let fine = purifier_core::profile::AirSample {
            coarse: None,
            ..effect.air
        };
        self.link.product.pm_band = p.band(fine).and_then(|b| u8::try_from(b).ok());
        if now_ms >= self.next_second {
            self.next_second = now_ms.saturating_add(1000);
            let hold = &mut self.link.product.air_hold;
            *hold = hold.saturating_sub(1).max(0);
        }
        let settings = self.ctl.settings();
        if settings.power && !self.powered {
            self.safety.clear_latch();
        }
        self.powered = settings.power;
        let mut requested = effect.rpm;
        if self.four() {
            // The band stays while the unit is off.
            if let Some((rpm, [low, medium, _])) = requested.zip(p.manual_rpm) {
                self.link.product.speed_band = Some(match rpm.get() {
                    v if v <= low => 1,
                    v if v <= medium => 2,
                    _ => 3,
                });
            }
            self.link.product.favorite_rpm = self.ctl.favorite_rpm();
        }
        if matches!(self.model, Model::Mb5 | Model::Vb4) && requested.is_some() {
            // The first half-second uses Favorite 0 on both boards. Without a
            // readable tag no mode runs faster than 600.
            if now_ms.saturating_sub(*self.started.get_or_insert(now_ms)) < 500 {
                requested = Rpm::new(p.sleep_rpm);
            } else if !self.tag_present && requested.is_some_and(|rpm| rpm.get() > 600) {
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
        let mut outputs = Outputs::default();
        if self.four() {
            let band = self.link.product.band;
            self.filter
                .step(now_ms, settings.power, band.unwrap_or_default());
            self.link.product.filter_missing = self.filter.missing();
            self.link.product.filter_days = self.filter.days_left();
            self.link.product.tag = self.filter.tag();
            if settings.power {
                self.rail = true;
            }
            outputs = Outputs {
                sensor,
                rail: self.rail,
                ask: line.send,
                light: light(settings.power, settings.brightness, band),
                tone: if self.settled {
                    self.tone(contacts)
                } else {
                    None
                },
            };
            self.contacts = contacts;
        }
        let snapshot = Snapshot {
            door_open: contacts & 1 != 0,
            stall_backoff: matches!(result.stall, StallState::Backoff { .. }),
            latched: result.stall == StallState::Latched,
            standstill,
            pm25: effect.air.pm25,
            pm_fault: effect.pm_fault
                && (!self.four() || self.sensor.awaited(now_ms) || self.sensor.dead()),
            filter: self.filter.life(),
            temp: effect.th.map(|t| t.0),
            rh: effect.th.map(|t| t.1),
            th_fault: effect.th_fault,
            curve: Some(link_service::curve_state(&self.ctl, effect.curve_out)),
            nvm_fault: self.storage_fault,
            particles: if effect.air.pm25.is_some() {
                self.extra
            } else {
                self.extra.stale()
            },
            motor: self.rpm.map(|rpm| Motor {
                rpm,
                target_rpm: speed.map_or(0, Rpm::get),
            }),
            ..Snapshot::default()
        };
        Decision {
            speed,
            snapshot,
            outputs,
        }
    }
}
