//! Appliance owns settings and control requests. Both adapters implement
//! purifier_runtime::pass::Adapter. See pass.rs for ordering and cycle.rs
//! for the shared RPM decision in crates/purifier-runtime/src.
//! Buffered ports start at runtime/ports.rs. Numeric MIoT starts at
//! runtime/segments/mod.rs with the compact transactional state in numeric.rs.
//! Both UART paths enter miio/mod.rs. GET 91:5 uses the firmware identity
//! from crates/link-service/src/firmware_version.rs on both paths.
//! The motor supervisor has exclusive authority over the applied drive.
//! See filter/mod.rs for filter wear, tag identity and radio reporting.
//! For board capabilities, see boards/purifier-boards/src/board/.
#![no_std]
#![forbid(unsafe_code)]

mod air_control;
mod filter;
mod miio;
mod model;
mod numeric;
mod outputs;
mod polling;
mod power_and_tone;
pub use power_and_tone::audible_feedback;
mod segment_display;
pub use numeric::Numeric;
pub use polling::Polling;
mod segment_keys;
use filter::TagAccount;
use link_service::{HostLink, Identity, Snapshot};
#[cfg(feature = "board")]
pub use model::MODEL;
pub use model::{motor, sounds};
use outputs::{Account, SensorPower, lights};
pub use outputs::{Outputs, Stats};
use product_inputs::{BufferedModel, Reading, Sample};
use purifier_boards::BoardProfile;

use purifier_core::{Controller, Mode, Request, Settings, motor::RpmSupervisor, profile::Rpm};
use purifier_profiles::numeric::DIRECT_FAVORITE_RPM;
use purifier_profiles::tone::Tone;
use purifier_runtime::{BufferedInputs, Supervisor};
pub use segment_display::SegmentDisplay;

pub use purifier_profiles::motor::Supply;
pub use purifier_profiles::wire::product;

/// What the originals allow without stored settings.
fn outputs_allowed(link: &mut HostLink) {
    let treatment = link.treatment();
    link.model_state.ionizer = treatment.ionizer;
    link.model_state.plasma.on = treatment.plasma;
    link.model_state.plasma.in_sleep = false;
    link.model_state.uv = treatment.uv;
}

/// Fallback in the absence of a recognised settings image.
pub const DEFAULTS: Settings = Settings::FACTORY;

/// Motor limits are distinct from the timer codec.
#[must_use]
pub fn supervisor(model: BufferedModel) -> RpmSupervisor {
    motor(model).supervisor(product(model).speeds)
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
    /// Fresh local channels for wear and statistics, without any radio hold.
    pub local_air: purifier_core::profile::AirSample,
}

/// A concrete interface avoids allocating OLED and storage state on an 8 KiB MCU.
#[derive(Clone)]
pub struct Appliance<I = BufferedIo> {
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
        brightness_max: u8,
    ) -> Self {
        Self {
            ctl: Controller::for_profile(settings, speeds, brightness_max)
                .expect("invalid purifier profile"),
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

/// Buffered I/O with a settings store and an independent motor executor.
pub struct BufferedIo {
    /// UART session and negotiated capabilities.
    link: HostLink,
    #[cfg(not(all(feature = "board", target_arch = "arm")))]
    model: BufferedModel,
    /// Sensor freshness, Auto and protocol deadlines owned by the control task.
    buffered: BufferedInputs,
    latest: Option<ParticleFrame>,
    unread_frame: bool,
    climate: Option<(u64, Reading)>,
    started: Option<u64>,
    settled: bool,
    sensor: SensorPower,
    storage_fault: bool,
    filter: TagAccount,
    standalone_filter: Option<filter::Standalone>,
    account: Account,
    rescan: bool,
    /// The open contact was reported: switch off in this pass.
    shut: bool,
    /// The motor fault is latched.
    latched: bool,
    rail: bool,
    contacts: u8,
    before: Option<Settings>,
    key_pressed: bool,
    next_second: u64,
}

impl BufferedIo {
    /// Firmware is compiled for one wiring. Host replay uses a runtime profile.
    #[inline(always)]
    fn model(&self) -> BufferedModel {
        #[cfg(all(feature = "board", target_arch = "arm"))]
        {
            MODEL
        }
        #[cfg(not(all(feature = "board", target_arch = "arm")))]
        {
            self.model
        }
    }
    fn ports(&self) -> model::OutputProfile {
        model::outputs(self.model())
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
    /// The buffered tasks share a link and a controller. Polling uses the
    /// interlocked key and numeric property handlers.
    pub fn controls(&mut self) -> (&mut Controller, &mut HostLink) {
        (&mut self.ctl, &mut self.io.link)
    }

    /// The active calibration and curve state for storage and reporting.
    pub fn controller(&self) -> &Controller {
        &self.ctl
    }

    /// Calibration and input access for the buffered runtime.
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
        let next = self
            .io
            .buffered
            .deadline(now, self.io.link.next_deadline_ms());
        self.io
            .link
            .air
            .as_ref()
            .map_or(next, |air| next.min(air.deadline(now.as_millis())))
    }

    /// Build a stopped controller. Motor timing values are our choice,
    /// pending per-board qualification. No settings have been applied yet.
    pub fn new(model: BufferedModel, identity: Identity, now: u64) -> Self {
        let mut app = Self::stopped(model, identity, now);
        app.enable_services();
        app
    }

    /// Initialize services in the resident controller. The ARM entry point
    /// keeps the diagnostic ring and source slots out of the startup stack.
    #[inline(never)]
    pub fn enable_services(&mut self) {
        #[cfg(all(target_arch = "arm", feature = "board"))]
        let recovery = const { purifier_boards::particle_recovery_ms(MODEL.product().board) };
        #[cfg(not(all(target_arch = "arm", feature = "board")))]
        let recovery = purifier_boards::particle_recovery_ms(self.io.model().product().board);
        let link = &mut self.io.link;
        outputs_allowed(link);
        link.air = Some(external_air::Sources::new());
        link.particles = Some(particle_diagnostics::Monitor::new(recovery));
    }

    /// Reserve the stopped controller in the Embassy main task before
    /// calling [Self::enable_services]. Host callers can use [Self::new].
    #[inline(never)]
    pub fn stopped(model: BufferedModel, identity: Identity, now: u64) -> Self {
        let p = product(model);
        let mut link = HostLink::new(identity, now, model);
        if matches!(
            model.product().storage,
            purifier_profiles::catalogue::Storage::Sparse(_)
        ) {
            link.model_state.unit_unset = true;
        }
        use purifier_core::freshness::{PM_STALE_MS, TH_STALE_MS};
        Self {
            ctl: Controller::for_profile(DEFAULTS, p.speeds, p.wire.controls.brightness_max)
                .expect("invalid purifier profile"),
            io: BufferedIo {
                link,
                #[cfg(not(all(feature = "board", target_arch = "arm")))]
                model,
                buffered: BufferedInputs::new(now, PM_STALE_MS, TH_STALE_MS),
                latest: None,
                climate: None,
                started: None,
                settled: false,
                sensor: SensorPower::new(crate::model::outputs(model).sensor, now),
                unread_frame: false,
                storage_fault: false,
                filter: TagAccount::new(model.product().filter_lifetime),
                standalone_filter: filter::Standalone::for_product(model.product()),
                account: Account::default(),
                rescan: false,
                shut: false,
                latched: false,
                rail: true,
                contacts: 0,
                before: None,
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

    /// Restore stopped defaults through normal settings writes. Keep the
    /// lifetime counters and the current filter account.
    pub fn factory_reset(&mut self) {
        self.io.link.close_air_session();
        let d = DEFAULTS;
        for request in [
            Request::SetChildLock(d.child_lock),
            Request::SetMode(d.mode),
            Request::SetFanLevel(d.fan_level),
            Request::SetFavoriteLevel(d.favorite_level),
            Request::SetBuzzer(d.buzzer),
            Request::SetBrightness(d.brightness),
            Request::SetPower(d.power),
        ] {
            // Profiles without manual speeds reject the level request.
            let _ = self.ctl.apply(request);
        }
        outputs_allowed(&mut self.io.link);
        self.io.link.model_state.gestures = false;
    }

    /// Resolve storage exactly once, before enabling operator inputs.
    pub fn restore(&mut self, settings: Option<Settings>) {
        if self.io.settled {
            return;
        }
        if let Some(valid) = settings.and_then(|s| {
            let profile = product(self.io.model());
            Controller::for_profile(s, profile.speeds, profile.wire.controls.brightness_max)
        }) {
            self.ctl = valid;
        }
        self.io.settled = true;
    }

    /// The settings memory cannot be read or holds nothing this board knows.
    pub fn storage_failed(&mut self) {
        self.io.storage_fault = true;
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

    /// Remember local key feedback for panels that stay silent on host changes.
    /// Other panels acknowledge the resulting setting change in power_and_tone.rs.
    pub fn key_pressed(&mut self) {
        self.io.key_pressed = true;
    }

    /// Apply start timing, account for the drive and publish peripheral outputs.
    fn drive_outputs(
        &mut self,
        now_ms: u64,
        contacts: u8,
        speed: Option<Rpm>,
        local_air: purifier_core::profile::AirSample,
        effect: &purifier_runtime::Effects,
    ) -> (Option<Rpm>, Outputs) {
        let settings = self.ctl.settings();
        let mut requested = effect.rpm;
        let p = product(self.io.model()).speeds;
        (
            self.io.link.model_state.band,
            self.io.link.model_state.pm_band,
        ) = product(self.io.model()).reported_bands(effect.air);
        if now_ms >= self.io.next_second {
            self.io.next_second = now_ms.saturating_add(1000);
            let hold = &mut self.io.link.model_state.air_hold;
            *hold = hold.saturating_sub(1).max(0);
            if settings.power {
                let rpm = speed.map_or(0, Rpm::get);
                self.io.account.second(p, rpm, local_air.pm25);
            }
        }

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
        let drive = crate::motor(self.io.model());
        let start_ms = drive.minimum_start_ms;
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
        let treatment = self.io.link.requested_treatment(settings.mode);
        // Only with a running fan behind closed covers, whatever the original allows.
        let charged = self.io.settled
            && settings.power
            && requested.is_some()
            && contacts == 0
            && !self.io.link.update_hold();
        let mut outputs = Outputs {
            ionizer: charged && (treatment.ionizer || treatment.plasma),
            uv: charged && treatment.uv,
            ..Outputs::default()
        };
        self.account_filter(now_ms, contacts, speed, local_air, requested);
        self.io.link.model_state.running_s = self.io.account.running_s();
        self.io.link.model_state.cleaned = self.io.account.stats.map(|s| (s.volume, s.mean()));
        outputs.tone = self.tone(contacts);
        // Keep the lamps dark before restore and during the MCU handover.
        if self.io.settled
            && !self.io.link.update_hold()
            && let Some(indicators) = self.io.ports().indicators
        {
            let on = settings.power && !self.io.latched;
            let band = effect.air_band;
            outputs.lights = lights(
                indicators,
                on,
                settings.brightness,
                band,
                effect.update_warning && !self.io.latched && contacts == 0,
            );
        }
        self.io.contacts = contacts;
        self.io.link.model_state.filter_missing = self.io.filter.missing();
        if product(self.io.model()).supply == purifier_profiles::boards::MotorSupply::Latched {
            if settings.power {
                self.io.rail = true;
            }
            outputs.rail = self.io.rail;
        }
        (requested, outputs)
    }
}

#[cfg(any(feature = "board", test))]
pub use miio::factory::{FactoryHal, Inputs as FactoryHalInputs};
