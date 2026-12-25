//! Nominal-RPM products. This module owns the same MIIO, control and
//! supervisor path on the host and in the four images.
#![no_std]
#![forbid(unsafe_code)]

mod four;
pub mod three;
use four::{Account, Filter, Lifetime, SensorPower, lights};
pub use four::{Outputs, Stats};
use link_service::{Front, Identity, Motor, Snapshot};
use product_inputs::{Model, Particles, Reading, Sample};
use purifier_core::{
    Controller, Door, Drive, Instant, Mode, Request, RpmMeter, Settings, StallState, Standstill,
    motor::{RpmLimits, RpmSupervisor, Safety},
    profile::Rpm,
};
use purifier_profiles::{
    motor,
    tone::{Speaker, Tone, Voice},
    wire,
};
use purifier_runtime::{Inputs, NominalCycle, Supervisor};

/// Select controller, link and UI data together.
#[must_use]
pub const fn product(model: Model) -> &'static wire::Product {
    match model {
        Model::Meb1 => &wire::MEB1,
        Model::Mb5 => &wire::MB5,
        Model::Mb5a => &wire::MB5A,
        Model::Vb4 => &wire::VB4,
        Model::Za1 => &wire::ZA1,
        // See `three`.
        Model::Mb3 => unreachable!(),
    }
}

/// Electrical parameters remain separate from the speed tables.
#[must_use]
pub const fn motor(model: Model) -> motor::MotorProfile {
    match model {
        Model::Meb1 => motor::MEB1,
        Model::Mb5 | Model::Mb5a => motor::MB5,
        Model::Vb4 => motor::VB4,
        Model::Za1 => motor::ZA1,
        Model::Mb3 => motor::MB3,
    }
}

/// What the originals allow without stored settings.
fn outputs_allowed(model: Model, link: &mut Front) {
    link.product.ionizer = matches!(model, Model::Mb5 | Model::Mb5a | Model::Vb4);
    link.product.plasma.on = matches!(model, Model::Meb1);
    link.product.plasma.in_sleep = false;
    link.product.uv = matches!(model, Model::Meb1);
}

/// The buzzer's tones of each model.
#[must_use]
pub const fn voice(model: Model) -> Voice {
    match model {
        Model::Meb1 => Voice::Elite,
        Model::Mb5 | Model::Mb5a => Voice::Four,
        Model::Vb4 => Voice::Pro,
        Model::Za1 => Voice::Smartmi,
        Model::Mb3 => Voice::Three,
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
    /// The other outputs.
    pub outputs: Outputs,
}

/// What the reader of the filter's tag tells an appliance and asks from it.
pub trait TagUser {
    /// The use on a tag that took the password. True: write [`Self::filter_use`] to it.
    fn tag_read(&mut self, uid: [u8; 7], use_s: u32) -> bool;
    /// Whether the tag's pages 4 to 7 still have to be read.
    fn tag_unnamed(&self) -> bool;
    /// Pages 4 to 7 of the tag that was read last.
    fn tag_pages(&mut self, pages: [u8; 16]);
    /// No tag, or none that can be read.
    fn tag_missing(&mut self);
    /// A responding reader alone does not establish that a tag is present.
    fn tag_present(&mut self, present: bool);
    /// Weighted use of the filter in seconds.
    fn filter_use(&self) -> u32;
    /// A scan of a known tag has ended, well or not. The next is due after the usual time.
    fn tag_written(&mut self);
    /// The tag has to be read now: a door was closed, or its use is behind.
    fn take_scan(&mut self) -> bool;
    /// Whether a tag was read since a door was last open.
    fn tag_known(&self) -> bool;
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
    /// Speed of the last pass.
    speed: Option<Rpm>,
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
    account: Account,
    rescan: bool,
    /// The open contact was reported: switch off in this pass.
    shut: bool,
    /// The motor fault is latched.
    latched: bool,
    rail: bool,
    motor: four::Motor,
    contacts: u8,
    before: Option<Settings>,
    held_for_update: bool,
    key_pressed: bool,
    next_second: u64,
}

impl Appliance {
    /// Build a stopped controller. Motor timing values are our choice,
    /// pending per-board qualification. No settings have been applied yet.
    pub fn new(model: Model, identity: Identity, now: u64) -> Self {
        let p = product(model);
        let (mut link, ctl) = Front::for_product(identity, now, DEFAULTS, p).unwrap();
        let minimum = Rpm::new(p.speeds.sleep_rpm).unwrap();
        let maximum = Rpm::new(*p.speeds.auto_rpm.last().unwrap()).unwrap();
        outputs_allowed(model, &mut link);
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
            speed: None,
            started: None,
            previous_pulses: 0,
            powered: false,
            settled: false,
            tag_present: false,
            sensor: SensorPower::new(model, now),
            held: None,
            extra: link_service::Particles::default(),
            storage_fault: false,
            filter: Filter::new(Lifetime::of(model)),
            account: Account::default(),
            rescan: false,
            shut: false,
            latched: false,
            rail: true,
            motor: four::Motor::default(),
            contacts: 0,
            before: None,
            held_for_update: false,
            key_pressed: false,
            next_second: 0,
        }
    }

    /// The plasma key of the Elite.
    pub fn toggle_plasma(&mut self) {
        let mode = self.ctl.settings().mode;
        let runs = self.link.product.plasma.runs(mode == Mode::Sleep);
        self.link.switch_plasma(!runs, mode);
    }

    /// Default settings. Each is stored as any change is. The Elite goes on running
    /// if it was on, as with its original firmware. Counters and the filter stay.
    pub fn factory_reset(&mut self) {
        let d = DEFAULTS;
        let power = self.model == Model::Meb1 && self.ctl.settings().power;
        for request in [
            Request::SetChildLock(d.child_lock),
            Request::SetMode(d.mode),
            Request::SetFanLevel(d.fan_level),
            Request::SetFavoriteLevel(d.favorite_level),
            Request::SetBuzzer(d.buzzer),
            Request::SetBrightness(d.brightness),
            Request::SetPower(power),
        ] {
            // Smartmi has no fan levels.
            let _ = self.ctl.apply(request);
        }
        outputs_allowed(self.model, &mut self.link);
        self.link.product.gestures = false;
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

    const fn four(&self) -> bool {
        matches!(self.model, Model::Mb5 | Model::Mb5a | Model::Vb4)
    }

    /// The counters of the 4 and 4 Pro as they were stored.
    pub fn restore_stats(&mut self, stats: Stats) {
        self.account.stats = Some(stats);
    }

    /// The counters to store. None without a memory for them.
    #[must_use]
    pub fn stats(&self) -> Option<Stats> {
        self.account.stats
    }

    /// An open door or lid switches the unit off, once the link has seen it
    /// open while on. Closing it changes nothing.
    fn contacts(&mut self, contacts: u8) {
        // The 4 and 4 Pro refuse to switch on with a result of their own. The others
        // accept it and stay off.
        self.link.product.power_refused = contacts != 0 && self.four();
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
        let speaker = Speaker::new(voice(self.model));
        let now = self.ctl.settings();
        let opened = contacts & !self.contacts != 0;
        let closed = contacts == 0 && self.contacts != 0;
        let update = self.link.update_hold();
        let offered = update && !self.held_for_update;
        self.held_for_update = update;
        let key = core::mem::take(&mut self.key_pressed);
        let Some(before) = self.before.replace(now) else {
            return now
                .buzzer
                .then_some(if now.power { Tone::Up } else { Tone::Down });
        };
        if now.child_lock != before.child_lock && speaker.lock_is_loud() {
            return Some(Tone::Lock);
        }
        if !now.buzzer {
            return None;
        }
        let power = now.power != before.power;
        if offered {
            Some(Tone::Update)
        } else if update {
            None
        } else if speaker.announces_opening() && opened {
            Some(Tone::Open)
        } else if power && speaker.follows_settings() {
            match (now.power, speaker.announces_opening() && contacts != 0) {
                (true, _) => Some(Tone::Up),
                (false, true) => None,
                (false, false) => Some(Tone::Down),
            }
        } else if opened && !now.power {
            Some(Tone::Open)
        } else if closed {
            Some(Tone::Closed)
        } else if !speaker.follows_settings() {
            key.then_some(Tone::Key)
        } else if now.child_lock != before.child_lock {
            Some(Tone::Lock)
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

    /// A key had an effect. Only the Smartmi has a tone for that.
    pub fn key_pressed(&mut self) {
        self.key_pressed = true;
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
        if self.settled {
            self.contacts(contacts);
        }
        let set = self.ctl.settings();
        let line = self.pm.line(now_ms);
        let scheduled = self.sensor.step(
            now_ms,
            self.settled && set.power && !self.latched,
            set.brightness > 0,
        );
        let sensor = line.hold.unwrap_or(scheduled);
        self.extra.serial = self.pm.serial();
        self.extra.kind = self.pm.kind().map(drv_pms::Kind::header);
        let mut reading = self.latest.take();
        if let Some((_, sample)) = reading {
            self.held = Some(sample);
            self.sensor.frame();
        } else if self.sensor.dead() {
            self.held = None;
        } else if !self.sensor.awaited(now_ms) {
            // Asleep, or just awake: the last reading stands.
            reading = self.held.map(|sample| (now_ms, sample));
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
            if set.power {
                let rpm = self.speed.map_or(0, Rpm::get);
                self.account.second(p, rpm, effect.air.pm25);
            }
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
        if matches!(self.model, Model::Mb5 | Model::Mb5a | Model::Vb4) && requested.is_some() {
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
        let mut speed = match result.drive {
            Drive::Stop => {
                self.started = None;
                None
            }
            Drive::Run(rpm) => Some(rpm),
        };
        let (mut supply, mut release) = (false, false);
        if self.model == Model::Meb1 {
            let ready;
            (supply, release, ready) = self.motor.step(now_ms, speed.is_some(), contacts != 0);
            speed = speed.filter(|_| ready);
        }
        if let Some(rpm) = self.meter.add(now_ms, pulses) {
            self.rpm = Some(rpm);
        }
        self.speed = speed;
        let standstill = self.standstill.step(now, speed.is_some(), pulses);
        self.link.observe_standstill(now_ms, standstill);
        self.link.product.grille_open = contacts & 2 != 0;
        let extra = &self.link.product;
        // Only with a running fan behind closed covers, whatever the original allows.
        let charged = self.settled
            && settings.power
            && speed.is_some()
            && contacts == 0
            && !self.link.update_hold();
        let mut outputs = Outputs {
            ionizer: charged && (extra.ionizer || extra.plasma.runs(settings.mode == Mode::Sleep)),
            uv: charged && extra.uv,
            sensor,
            rail: supply,
            release,
            ..Outputs::default()
        };
        if let Some(hours) = self.link.product.filter_set.take() {
            self.filter.set_hours(hours);
        }
        let band = self.link.product.band.unwrap_or_default();
        self.filter.step(now_ms, settings.power, band);
        self.link.product.filter_days = self.filter.days_left();
        self.link.product.tag = self.filter.tag();
        self.link.product.running_s = self.account.running_s();
        self.link.product.cleaned = self.account.stats.map(|s| (s.volume, s.mean()));
        self.latched = result.stall == StallState::Latched;
        if self.settled {
            outputs.tone = self.tone(contacts);
        }
        // Dark until the settings are known, and while an update is under way.
        if self.settled && !self.link.update_hold() {
            let on = settings.power && !self.latched;
            let band = self.link.product.band;
            outputs.lights = lights(self.model, on, settings.brightness, band);
        }
        self.contacts = contacts;
        if self.four() {
            self.link.product.filter_missing = self.filter.missing();
            if settings.power {
                self.rail = true;
            }
            outputs.rail = self.rail;
            outputs.ask = line.send;
        }
        let snapshot = Snapshot {
            door_open: contacts & 1 != 0,
            stall_backoff: matches!(result.stall, StallState::Backoff { .. }),
            latched: result.stall == StallState::Latched,
            standstill,
            pm25: effect.air.pm25,
            pm_fault: effect.pm_fault && (self.sensor.awaited(now_ms) || self.sensor.dead()),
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

impl TagUser for Appliance {
    fn tag_present(&mut self, present: bool) {
        self.tag_present = present;
    }
    fn tag_read(&mut self, uid: [u8; 7], use_s: u32) -> bool {
        self.tag_present = true;
        self.filter.read(uid, use_s)
    }
    fn tag_unnamed(&self) -> bool {
        self.filter.tag().is_some_and(|tag| tag.pages.is_none())
    }
    fn tag_pages(&mut self, pages: [u8; 16]) {
        self.filter.describe(pages);
    }
    fn tag_missing(&mut self) {
        self.tag_present = false;
        self.filter.lost();
    }
    fn filter_use(&self) -> u32 {
        self.filter.use_s()
    }
    fn tag_written(&mut self) {
        self.filter.written();
    }
    fn take_scan(&mut self) -> bool {
        core::mem::take(&mut self.rescan) || self.filter.write_due()
    }
    fn tag_known(&self) -> bool {
        self.filter.known()
    }
}
