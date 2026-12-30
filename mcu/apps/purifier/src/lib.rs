//! One Appliance owns the settings and motor demand on every purifier.
//! Both constructors use purifier_core::Controller and mcu/crates/profiles/src/lib.rs.
//! OLED boards enter through runtime/ports.rs and run the independent motor
//! task in motor.rs. The 3C and 4 Lite enter through
//! runtime/segments/mod.rs. See segment_keys.rs for
//! button actions and `impl Appliance<SegmentPanel>` below for contact, power,
//! stall and clock_hz. See polled_inputs.rs for feedback, segment_display.rs for
//! digit RAM and miot/ for radio I/O.
//! Board maps live together in boards/purifier-boards/src/board/.
#![no_std]
#![forbid(unsafe_code)]

mod filter_usage;
mod miot;
mod model;
mod outputs;
mod polled_inputs;
mod power_and_tone;
mod segment_display;
pub use polled_inputs::PolledInputs;
mod segment_keys;
use link_service::{HostLink, Identity, MotorSpeeds, Snapshot};
use miot::telemetry::Telemetry;
#[cfg(feature = "board")]
pub use model::MODEL;
pub use model::{motor, voice};
use outputs::{Account, Filter, SensorPower, lights};
pub use outputs::{Outputs, Stats};
use product_inputs::{Model, Reading, Sample};
use purifier_boards::BoardProfile;

use purifier_core::{
    Controller, Mode, Request, Settings,
    motor::{RpmLimits, RpmSupervisor},
    profile::Rpm,
};
use purifier_profiles::segmented::DIRECT_FAVORITE_RPM;
use purifier_profiles::tone::Tone;
use purifier_runtime::{Cycle, Inputs, Supervisor};
pub use segment_display::SegmentDisplay;
use segment_keys::Press;

pub use outputs::Motor as Supply;
pub use purifier_profiles::wire::product;

/// What the originals allow without stored settings.
fn outputs_allowed(model: Model, link: &mut HostLink) {
    use model::Treatment;
    let treatment = model::outputs(model).treatment;
    link.model_state.ionizer = matches!(treatment, Treatment::Ionizer);
    link.model_state.plasma.on = matches!(treatment, Treatment::PlasmaAndUv);
    link.model_state.plasma.in_sleep = false;
    link.model_state.uv = link.model_state.plasma.on;
}

/// Fallback in the absence of a recognised settings image.
pub const DEFAULTS: Settings = Settings::FACTORY;

/// Motor limits are distinct from the timer codec.
#[must_use]
pub fn supervisor(model: Model) -> RpmSupervisor {
    let p = product(model);
    let minimum = Rpm::new(p.speeds.sleep_rpm).unwrap();
    let maximum = Rpm::new(*p.speeds.auto_rpm.last().unwrap()).unwrap();
    RpmSupervisor::new(Some(RpmLimits::for_range(minimum, maximum))).unwrap()
}

/// Published by the motor executor after applying its independent decision.
#[derive(Default)]
pub struct Feedback {
    /// Actual timer command.
    pub applied: Option<Rpm>,
    /// Tachometer reading, once a full window elapsed.
    pub measured: Option<u16>,
    /// Standstill qualified for an update.
    pub stopped: bool,
    /// Interlock, retry and fault levels and their latched edges.
    pub supervisor: Supervisor,
}

/// Result of a completed control pass.
pub struct Decision {
    /// Requested speed, subject to the independent motor supervisor.
    pub speed: Option<Rpm>,
    /// Sensor, interlock and motor telemetry for this pass.
    pub snapshot: Snapshot,
    /// The other outputs.
    pub outputs: Outputs,
    /// Index and PWM duty for the independent indicator task.
    pub indicator: (Option<u8>, u8),
    /// Fresh local channels for wear and statistics, without any radio hold.
    pub local_air: purifier_core::profile::AirSample,
}

/// A concrete interface avoids allocating OLED and storage state on an 8 KiB MCU.
#[derive(Clone)]
pub struct Appliance<I = Oled> {
    /// The panel and the UART both issue requests to this controller.
    ctl: Controller,
    /// Peripherals and protocol state for the selected interface.
    io: I,
}

impl<I> Appliance<I> {
    fn from_profile(
        io: I,
        settings: Settings,
        speeds: &'static purifier_core::profile::SpeedProfile,
    ) -> Self {
        Self {
            ctl: Controller::for_profile(settings, speeds).expect("invalid purifier profile"),
            io,
        }
    }

    /// The last accepted requests, before the independent motor interlocks.
    pub fn settings(&self) -> Settings {
        self.ctl.settings()
    }
}

/// A complete frame retains its acquisition time across sensor sleep.
#[derive(Clone, Copy)]
struct ParticleFrame {
    at_ms: u64,
    raw_pm25: u16,
    sample: Sample,
}

impl ParticleFrame {
    fn fresh(self, now_ms: u64) -> bool {
        now_ms.saturating_sub(self.at_ms) < u64::from(purifier_core::freshness::PM_STALE_MS.get())
    }
}

/// Service 91 combines the current sample with the driver's latest identity.
/// A serial reply can arrive after the measurement without renewing it.
fn particle_fields(
    sample: Option<Sample>,
    driver: Option<&drv_pms::Driver>,
) -> link_service::Particles {
    link_service::Particles {
        pm1: sample.and_then(|s| s.pm1),
        pm10: sample.and_then(|s| s.pm10),
        fan: sample.and_then(|s| s.fan),
        serial: driver.and_then(|d| d.identity().serial),
        kind: driver.and_then(|d| d.kind()).map(drv_pms::Kind::header),
    }
}

/// Particle input to a control pass. A metadata update cannot renew Auto.
pub struct ParticleSnapshot {
    /// Acquisition time in ms and concentration in µg/m³ for a new frame.
    pub fine: Option<(u64, u16)>,
    /// Original word for the OEM reporting range only.
    pub raw_pm25: Option<u16>,
    /// Auto floor input from the same frame.
    pub coarse: Option<drv_pms::CoarseIndex>,
    /// Qualified mass from the latest measurement, gated by freshness in the control loop.
    pub display_pm10: Option<u16>,
    /// Companion values may include a serial received after the last measurement.
    pub extra: link_service::Particles,
}

/// OLED interface with a persistent settings store and a dedicated motor executor.
pub struct Oled {
    /// UART session and negotiated capabilities.
    link: HostLink,
    model: Model,
    /// Sensor freshness, Auto and protocol deadlines owned by the control task.
    cycle: Cycle,
    latest: Option<ParticleFrame>,
    unread_frame: bool,
    climate: Option<(u64, Reading)>,
    /// Speed of the last pass.
    speed: Option<Rpm>,
    started: Option<u64>,
    settled: bool,
    sensor: SensorPower,
    storage_fault: bool,
    filter: Filter,
    account: Account,
    rescan: bool,
    /// The open contact was reported: switch off in this pass.
    shut: bool,
    /// The motor fault is latched.
    latched: bool,
    rail: bool,
    contacts: u8,
    before: Option<Settings>,
    held_for_update: bool,
    key_pressed: bool,
    next_second: u64,
}

impl Oled {
    fn ports(&self) -> model::OutputProfile {
        // The firmware owns a fixed set of ports. Host replay selects them at startup.
        #[cfg(all(feature = "board", target_arch = "arm"))]
        let model = MODEL;
        #[cfg(not(all(feature = "board", target_arch = "arm")))]
        let model = self.model;
        model::outputs(model)
    }

    /// Consume each accepted frame once. A missed wake cycle invalidates
    /// the retained report when the sensor power policy declares it dead.
    fn take_particle_frame(&mut self) -> Option<ParticleFrame> {
        if core::mem::take(&mut self.unread_frame) {
            self.sensor.frame();
            return self.latest;
        }
        if self.sensor.dead() {
            self.latest = None;
        }
        None
    }
}

impl Appliance {
    /// OLED tasks share a link and a controller. The segment panel accepts
    /// power only through its interlocked key and numeric property handlers.
    pub fn controls(&mut self) -> (&mut Controller, &mut HostLink) {
        (&mut self.ctl, &mut self.io.link)
    }

    /// The active calibration and curve state for storage and reporting.
    pub fn controller(&self) -> &Controller {
        &self.ctl
    }

    /// Calibration and input access for the OLED runtime.
    pub fn controller_mut(&mut self) -> &mut Controller {
        &mut self.ctl
    }

    /// The state visible to display and storage tasks.
    pub fn link(&self) -> &HostLink {
        &self.io.link
    }

    /// UART and control share the same negotiated link.
    pub fn link_mut(&mut self) -> &mut HostLink {
        &mut self.io.link
    }

    /// Earliest sensor, control or link deadline in milliseconds.
    pub fn deadline(&self, now: purifier_core::Instant) -> u64 {
        let next = self.io.cycle.deadline(now, self.io.link.next_deadline_ms());
        self.io
            .link
            .air
            .as_ref()
            .map_or(next, |air| next.min(air.deadline(now.as_millis())))
    }

    /// Advance the controller and expose only the current frame's fresh index.
    fn step_with_coarse(
        &mut self,
        inputs: Inputs,
        coarse: Option<drv_pms::CoarseIndex>,
    ) -> purifier_runtime::Effects {
        // Climate is detail-only. Smartmi's local TVOC index is not ppb.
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

    /// Build a stopped controller. Motor timing values are our choice,
    /// pending per-board qualification. No settings have been applied yet.
    pub fn new(model: Model, identity: Identity, now: u64) -> Self {
        let mut app = Self::stopped(model, identity, now);
        app.enable_services();
        app
    }

    /// Initialize services in the resident controller. The ARM entry point
    /// keeps the diagnostic ring and source slots out of the startup stack.
    #[inline(never)]
    pub fn enable_services(&mut self) {
        let model = self.io.model;
        let link = &mut self.io.link;
        outputs_allowed(model, link);
        link.air = Some(external_air::Sources::new());
        link.particles = Some(particle_diagnostics::Monitor::new(
            purifier_boards::particle_recovery_ms(model.hardware()),
        ));
    }

    /// Reserve the stopped controller in the Embassy main task before
    /// calling [Self::enable_services]. Host callers can use [Self::new].
    #[inline(never)]
    pub fn stopped(model: Model, identity: Identity, now: u64) -> Self {
        let p = product(model);
        use purifier_core::freshness::{PM_STALE_MS, TH_STALE_MS};
        Self {
            ctl: Controller::for_profile(DEFAULTS, p.speeds).expect("invalid purifier profile"),
            io: Oled {
                link: HostLink::new(identity, now, model),
                model,
                cycle: Cycle::new(now, PM_STALE_MS, TH_STALE_MS),
                latest: None,
                climate: None,
                speed: None,
                started: None,
                settled: false,
                sensor: SensorPower::new(model, now),
                unread_frame: false,
                storage_fault: false,
                filter: Filter::new(model::outputs(model).filter),
                account: Account::default(),
                rescan: false,
                shut: false,
                latched: false,
                rail: true,
                contacts: 0,
                before: None,
                held_for_update: false,
                key_pressed: false,
                next_second: 0,
            },
        }
    }

    /// The plasma key of the Elite.
    pub fn toggle_plasma(&mut self) {
        let mode = self.ctl.settings().mode;
        let runs = self.io.link.model_state.plasma.runs(mode == Mode::Sleep);
        self.io.link.switch_plasma(!runs, mode);
    }

    /// Default settings. Each is stored as any change is. The Elite goes on running
    /// if it was on, as with its original firmware. Counters and the filter stay.
    pub fn factory_reset(&mut self) {
        self.io.link.close_air_session();
        let d = DEFAULTS;
        let power = if self.io.ports().preserve_power {
            self.ctl.settings().power
        } else {
            d.power
        };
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
        outputs_allowed(self.io.model, &mut self.io.link);
        self.io.link.model_state.gestures = false;
    }

    /// Resolve storage exactly once, before enabling operator inputs.
    pub fn restore(&mut self, settings: Option<Settings>) {
        if self.io.settled {
            return;
        }
        if let Some(valid) =
            settings.and_then(|s| Controller::for_profile(s, product(self.io.model).speeds))
        {
            self.ctl = valid;
        }
        self.io.settled = true;
    }

    /// The settings memory cannot be read or holds nothing this board knows.
    pub fn storage_failed(&mut self) {
        self.io.storage_fault = true;
    }

    /// The use on a tag that took the password. True: write [`Self::filter_use`]
    /// to it.
    pub fn tag_read(&mut self, uid: [u8; 7], use_s: u32) -> bool {
        self.io.filter.read(uid, use_s)
    }

    /// Pages 4 to 7 of the tag that was read last.
    pub fn tag_pages(&mut self, pages: [u8; 16]) {
        self.io.filter.describe(pages);
    }

    /// No tag, or none that can be read.
    pub fn tag_missing(&mut self) {
        self.io.filter.lost();
    }

    /// The counters of the 4 and 4 Pro as they were stored.
    pub fn restore_stats(&mut self, stats: Stats) {
        self.io.account.stats = Some(stats);
    }

    /// The counters to store. None without a memory for them.
    #[must_use]
    pub fn stats(&self) -> Option<Stats> {
        self.io.account.stats
    }

    /// Weighted use of the filter in seconds.
    #[must_use]
    pub fn filter_use(&self) -> u32 {
        self.io.filter.use_s()
    }

    /// A scan of a known tag has ended, well or not. The next is due after the
    /// usual time.
    pub fn tag_written(&mut self) {
        self.io.filter.written();
    }

    /// Pair an outstanding use update with the tag that earned it.
    #[must_use]
    pub fn pending_tag_write(&self) -> Option<([u8; 7], u32)> {
        if self.io.filter.write_due() {
            Some((self.io.filter.tag()?.uid, self.io.filter.use_s()))
        } else {
            None
        }
    }

    /// The tag has to be read now: a door was closed, or its use is behind.
    pub fn take_scan(&mut self) -> bool {
        core::mem::take(&mut self.io.rescan) || self.io.filter.write_due()
    }

    /// Whether a tag was read since a door was last open.
    #[must_use]
    pub fn tag_known(&self) -> bool {
        self.io.filter.known()
    }

    /// Remember local key feedback for panels that stay silent on host changes.
    /// Other panels acknowledge the resulting setting change in power_and_tone.rs.
    pub fn key_pressed(&mut self) {
        self.io.key_pressed = true;
    }

    /// Process a complete or fragmented MIIO line.
    pub fn receive(&mut self, now: u64, bytes: &[u8]) {
        self.io.link.on_bytes(now, bytes, &mut self.ctl);
    }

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
    /// Apply the timing of the switched drive, its directly wired outputs and tag counter.
    fn panel_outputs(
        &mut self,
        now_ms: u64,
        contacts: u8,
        speed: Option<Rpm>,
        local_air: purifier_core::profile::AirSample,
        effect: &purifier_runtime::Effects,
    ) -> (Option<Rpm>, Outputs) {
        let settings = self.ctl.settings();
        let mut requested = effect.rpm;
        let p = product(self.io.model).speeds;
        (
            self.io.link.model_state.band,
            self.io.link.model_state.pm_band,
        ) = product(self.io.model).reported_bands(effect.air);
        if now_ms >= self.io.next_second {
            self.io.next_second = now_ms.saturating_add(1000);
            let hold = &mut self.io.link.model_state.air_hold;
            *hold = hold.saturating_sub(1).max(0);
            if settings.power {
                let rpm = self.io.speed.map_or(0, Rpm::get);
                self.io.account.second(p, rpm, effect.air.pm25);
            }
        }

        if self.io.ports().report_speed_level {
            // The band stays while the unit is off.
            if let Some((rpm, [low, medium, _])) = requested.zip(p.manual_rpm) {
                // Property 2:5 describes the requested level. Reporting every
                // intermediate ramp crossing would add spurious radio packets.
                let target = Rpm::new(effect.curve_out.curve_target).unwrap_or(rpm);
                self.io.link.model_state.speed_band = Some(match target.get() {
                    v if v <= low => 1,
                    v if v <= medium => 2,
                    _ => 3,
                });
            }
            self.io.link.model_state.favorite_rpm = self.ctl.favorite_rpm();
        }
        let start_ms = self.io.ports().minimum_start_ms;
        if start_ms > 0 && requested.is_some() {
            // Both fan drives start at their minimum for half a second.
            // Filter identity only affects accounting and diagnostics.
            if now_ms.saturating_sub(*self.io.started.get_or_insert(now_ms)) < u64::from(start_ms) {
                requested = Rpm::new(p.sleep_rpm);
            }
        }
        if requested.is_none() {
            self.io.started = None;
        }
        self.io.link.model_state.grille_open = contacts & 2 != 0;
        let extra = &self.io.link.model_state;
        // Only with a running fan behind closed covers, whatever the original allows.
        let charged = self.io.settled
            && settings.power
            && requested.is_some()
            && contacts == 0
            && !self.io.link.update_hold();
        let mut outputs = Outputs {
            ionizer: charged && (extra.ionizer || extra.plasma.runs(settings.mode == Mode::Sleep)),
            uv: charged && extra.uv,
            ..Outputs::default()
        };
        if let Some(hours) = self.io.link.model_state.filter_set.take() {
            self.io.filter.set_hours(hours);
        }
        self.io.filter.step(
            now_ms,
            speed.is_some(),
            local_air.band().unwrap_or_default(),
        );
        self.io.link.model_state.filter_days = self.io.filter.days_left();
        self.io.link.model_state.tag = self.io.filter.tag();
        self.io.link.model_state.running_s = self.io.account.running_s();
        self.io.link.model_state.cleaned = self.io.account.stats.map(|s| (s.volume, s.mean()));
        if self.io.settled {
            outputs.tone = self.tone(contacts);
        }
        // Dark until the settings are known, and while an update is under way.
        if self.io.settled && !self.io.link.update_hold() {
            let on = settings.power && !self.io.latched;
            let band = effect.air_band;
            outputs.lights = lights(self.io.model, on, settings.brightness, band);
        }
        self.io.contacts = contacts;
        if self.io.ports().switched_rail {
            self.io.link.model_state.filter_missing = self.io.filter.missing();
            if settings.power {
                self.io.rail = true;
            }
            outputs.rail = self.io.rail;
        }
        self.io.speed = speed;
        (requested, outputs)
    }
}

/// Two-key segment display with numeric MIoT. The polling adapter samples
/// the contact, tachometer and sensors and reconciles EEPROM settings.
#[derive(Clone)]
pub struct SegmentPanel {
    board: &'static BoardProfile,
    keys: [Press; 2],
    input_started: bool,
    open: bool,
    stalled: bool,
    pm: Option<(u64, u16)>,
    particles: link_service::Particles,
    coarse: Option<drv_pms::CoarseIndex>,
    image: Option<(u32, u32)>,
    last_climate_ms: u64,
    extension_until: u64,
    auto_clock: Option<u16>,
    climate: Option<(i16, u8)>,
    telemetry: Telemetry,
    event: Option<(u16, u16)>,
    display_enabled: bool,
    wake_display: bool,
    temperature_unit: u8,
    usage: filter_usage::Usage,
    reset_cause: u8,
    storage_fault: bool,
    backoff: bool,
    identify: link_service::Identify,
    identify_chirp: bool,
    host_seen_ms: u64,
    curve_out: link_service::CurveOutput,
    curve_epoch: u8,
}

impl Appliance<SegmentPanel> {
    /// Start powered off. Apply a valid settings record when the I²C read completes.
    pub fn with_segments(board: &'static BoardProfile) -> Self {
        let speeds = board.speeds;
        let settings = Settings {
            brightness: speeds.brightness_max,
            favorite_level: (speeds.favorite_rpm.len() - 1) as u8,
            ..DEFAULTS
        };
        let io = SegmentPanel {
            board,
            keys: [Press::Released; 2],
            input_started: false,
            open: false,
            stalled: false,
            pm: None,
            particles: link_service::Particles::default(),
            coarse: None,
            image: None,
            last_climate_ms: 0,
            extension_until: 0,
            auto_clock: None,
            climate: None,
            telemetry: Telemetry::new(board),
            event: None,
            display_enabled: true,
            wake_display: false,
            temperature_unit: 1,
            usage: filter_usage::Usage::initial(
                board.protocol.properties == purifier_profiles::segmented::PropertyLayout::Indexed,
            ),
            reset_cause: 0,
            storage_fault: false,
            backoff: false,
            identify: link_service::Identify::OFF,
            identify_chirp: false,
            host_seen_ms: 0,
            curve_out: link_service::CurveOutput::default(),
            curve_epoch: 0,
        };
        Self::from_profile(io, settings, speeds)
    }

    /// A valid command wins over a late EEPROM read, even when the
    /// requested value equals a default. GET and idle polls are not writes.
    pub fn can_restore_settings(&self) -> bool {
        !self.io.input_started
    }

    /// An opening cancels the last power request even with locked controls.
    pub fn contact(&mut self, open: bool) {
        if open && !self.io.open {
            if self.indexed() {
                self.io.telemetry.filter_contact_opened = true;
            }
            if self.settings().power && self.reports_enabled() {
                self.io.event = Some((9, 3));
            }
            self.power(false);
        }
        self.io.open = open;
    }

    /// Storage faults are independent of whether the user changed a setting.
    pub fn set_storage_fault(&mut self, failed: bool) {
        self.io.storage_fault = failed;
    }

    /// Dequeue the identify tone once, independently of the key-tone preference.
    pub fn take_identify_chirp(&mut self) -> bool {
        core::mem::take(&mut self.io.identify_chirp)
    }

    /// Sets the reason captured while restoring the independent motor latch.
    pub fn set_reset_cause(&mut self, cause: u8) {
        self.io.reset_cause = cause;
    }

    /// Restore the motor inhibit before the first key sample or radio command.
    /// A release carried across reset is not a new local acknowledgement.
    pub fn restore_motor_latch(&mut self) {
        self.io.stalled = true;
        self.io.keys = [Press::Cancelled; 2];
        self.power(false);
    }

    /// The board retains this bit across warm resets, independently of settings.
    #[must_use]
    pub fn motor_latched(&self) -> bool {
        self.io.stalled
    }

    /// Inhibit remote restarts until a local acknowledgement.
    pub fn stall(&mut self) {
        self.io.stalled = true;
        self.power(false);
        if self.reports_enabled() {
            self.io.event = Some((9, 1));
        }
    }

    fn power(&mut self, on: bool) {
        let power = on && !self.io.open && !self.io.stalled;
        let changed = power != self.settings().power;
        // An accepted operator request invalidates earlier conditional writes,
        // even when it repeats the current state.
        let _ = self.ctl.apply(Request::SetPower(power));
        self.power_effects(changed);
    }

    fn power_effects(&mut self, changed: bool) {
        if changed {
            self.io.auto_clock = None;
            self.schedule_power_report(self.settings().power);
        }
        if !self.settings().power {
            self.io.wake_display = false;
            for key in &mut self.io.keys {
                if matches!(key, Press::Held(_)) {
                    *key = Press::Cancelled;
                }
            }
        }
    }

    /// Frame completion time and valid PM2.5 in µg/m³. Polls do not renew the timestamp.
    pub fn particles(&mut self, pm: Option<(u64, u16)>) {
        self.io.pm = pm;
        self.io.particles = link_service::Particles::default();
        self.io.coarse = None;
    }

    /// Temperature in whole degrees C and relative humidity in percent.
    pub fn environment(&mut self, climate: Option<(i16, u8)>) {
        if climate.is_some() {
            self.io.last_climate_ms = self.io.telemetry.now_ms;
        }
        self.io.climate = climate;
    }

    /// Requested timer rate before the independent safety decision in
    /// [`PolledInputs::drive_hz`]. The ramp must advance even when
    /// neither radio telemetry nor tachometer readings are being refreshed.
    // Release the curve's working space before formatting a radio reply.
    #[inline(never)]
    pub fn clock_hz(&mut self, now_ms: u64, inputs: &mut PolledInputs) -> u16 {
        // The polled UART needs service between individual bytes. A new sensor
        // frame can change the Auto clock only on a ramp tick. Never defer a
        // contact, a stall, a power transition or a change to a fixed speed.
        if now_ms >= self.io.extension_until && inputs.air_session.close(&mut inputs.air) {
            self.io.auto_clock = None;
        }
        let auto = self.ctl.settings().power
            && self.ctl.settings().mode == Mode::Auto
            && !self.io.open
            && !self.io.stalled;
        if auto
            && let Some(hz) = self.io.auto_clock
            && now_ms < inputs.curve.deadline()
        {
            return hz;
        }
        let mut input = Inputs {
            now_ms,
            nv_handed_over: true,
            pm: self.io.pm,
            ..Inputs::default()
        };
        input.supervisor.now.door_open = self.io.open;
        input.supervisor.now.latched = self.io.stalled;
        let air = purifier_core::profile::AirSample {
            pm25: self.io.pm.map(|(_, value)| value),
            coarse: inputs.coarse(now_ms),
        };
        let (rpm, curve_out) =
            inputs
                .curve
                .step_with_sources(input, air, &mut self.ctl, false, Some(&mut inputs.air));
        self.io.curve_out = curve_out;
        let hz = rpm.map_or(0, Rpm::whole_hz);
        self.io.auto_clock = (auto && hz > 0).then_some(hz);
        hz
    }
}
