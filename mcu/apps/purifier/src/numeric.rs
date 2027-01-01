//! Numeric MIoT snapshots. A batch mutates a candidate copy. Only a
//! successful batch replaces the live state. The sampling loop retains the
//! sensor UART, air history, source slots and motor supervisor across copies.
mod preferences;

use crate::{
    Appliance, BoardProfile, DEFAULTS, Request, Settings, filter::NumericUsage, miio::Telemetry,
};
use purifier_core::panel::Press;

#[derive(Clone, Copy)]
pub(super) struct PanelState {
    pub(super) keys: [Press; 2],
    pub(super) display_enabled: bool,
    pub(super) wake_display: bool,
    pub(super) temperature_unit: u8,
    pub(super) temperature_unit_requested: bool,
    pub(super) identify: link_service::Identify,
    pub(super) identify_chirp: bool,
}

#[derive(Clone, Copy)]
pub(super) struct MotorState {
    pub(super) open: bool,
    pub(super) stalled: bool,
    pub(super) backoff: bool,
}

#[derive(Clone, Copy)]
pub(super) struct Measurements {
    pub(super) pm: Option<(u64, u16)>,
    pub(super) particles: link_service::Particles,
    pub(super) coarse: Option<drv_pms::CoarseIndex>,
    pub(super) climate: Option<(i16, u8)>,
    pub(super) last_climate_ms: u64,
}

/// Facts shared by the wire encoders, independent of how the board runs them.
#[derive(Clone, Copy)]
pub struct Configuration {
    pub(crate) protocol: &'static purifier_profiles::numeric::ProtocolProfile,
    pub(crate) brightness_limit: Option<u8>,
    pub(crate) speeds: &'static purifier_core::profile::SpeedProfile,
    pub(crate) filter_lifetime: purifier_core::filter::Lifetime,
    pub(crate) has_climate: bool,
    pub(crate) temperature_c: Option<(i32, i32)>,
}

pub trait Projection: Clone {
    const FACTORY: bool = false;

    fn configuration(&self) -> Configuration;
    fn filter_seconds(&self) -> Option<u32>;
    fn reset_filter(&mut self);

    fn refuses_power(&self) -> bool {
        false
    }
    fn can_reset_filter(&self) -> bool {
        true
    }
}

/// Compact configuration and persisted wear of the register-polled appliance.
#[derive(Clone)]
pub struct Segments {
    #[cfg(not(all(feature = "segments", target_os = "none")))]
    board: &'static BoardProfile,
    pub(super) usage: NumericUsage,
}

impl Segments {
    const fn board(&self) -> &'static BoardProfile {
        #[cfg(all(feature = "segments", target_os = "none"))]
        {
            Numeric::SELECTED_BOARD
        }
        #[cfg(not(all(feature = "segments", target_os = "none")))]
        {
            self.board
        }
    }
}

impl Configuration {
    const fn from_board(board: &'static BoardProfile) -> Self {
        Self {
            protocol: board.protocol,
            brightness_limit: board.brightness_max(),
            speeds: board.speeds,
            filter_lifetime: board.filter_lifetime,
            has_climate: board.resources.climate.is_some(),
            temperature_c: board.temperature_c(),
        }
    }
}

impl Projection for Segments {
    #[inline]
    fn configuration(&self) -> Configuration {
        // Resolve the complete projection once, including the display map.
        // Each numeric property can then read just its selected constant.
        #[cfg(all(feature = "segments", target_os = "none"))]
        {
            const { Configuration::from_board(Numeric::SELECTED_BOARD) }
        }
        #[cfg(not(all(feature = "segments", target_os = "none")))]
        {
            Configuration::from_board(self.board())
        }
    }

    fn filter_seconds(&self) -> Option<u32> {
        Some(self.usage.report_seconds())
    }
    fn reset_filter(&mut self) {
        self.usage.reset();
    }
}

/// Copyable operator state and telemetry for atomic numeric MIoT commands.
#[derive(Clone)]
pub struct Numeric<B = Segments> {
    pub(crate) binding: B,
    pub(super) sensors: Measurements,
    pub(super) motor: MotorState,
    pub(super) panel: PanelState,
    pub(super) image: Option<(u32, u32)>,
    pub(super) extension_until: u64,
    pub(super) demand: purifier_runtime::Demand,
    pub(super) telemetry: Telemetry,
    pub(super) event: Option<(u16, u16)>,
    pub(super) reset_cause: u8,
    pub(super) storage_fault: bool,
    pub(super) host_seen_ms: u64,
    pub(super) curve_epoch: u8,
}

impl Numeric {
    /// Resolve the single board of this firmware at compile time. The host
    /// adapter instead accepts a profile from the fixture exercising it.
    #[cfg(all(feature = "segments", target_os = "none"))]
    pub const SELECTED_BOARD: &'static BoardProfile =
        match purifier_profiles::Target::selected(env!("PRODUCT")) {
            Some(target @ purifier_profiles::Target::Polled(_)) => {
                &BoardProfile::bind(target.product())
            }
            _ => panic!("register adapter requires a board with numeric bindings"),
        };

    #[inline]
    pub(super) const fn board(&self) -> &'static BoardProfile {
        self.binding.board()
    }
}

impl<B: Projection> Numeric<B> {
    pub(crate) fn protocol(&self) -> &'static purifier_profiles::numeric::ProtocolProfile {
        self.binding.configuration().protocol
    }

    pub(crate) fn brightness_limit(&self) -> Option<u8> {
        self.binding.configuration().brightness_limit
    }

    pub(crate) fn speeds(&self) -> &'static purifier_core::profile::SpeedProfile {
        self.binding.configuration().speeds
    }

    pub(crate) fn filter_lifetime(&self) -> purifier_core::filter::Lifetime {
        self.binding.configuration().filter_lifetime
    }

    pub(crate) fn has_climate(&self) -> bool {
        self.binding.configuration().has_climate
    }

    pub(crate) fn temperature_c(&self) -> Option<(i32, i32)> {
        self.binding.configuration().temperature_c
    }
}

impl Appliance<Numeric> {
    /// Start the product selected for this numeric firmware.
    #[cfg(all(feature = "segments", target_os = "none"))]
    pub fn selected_segments() -> Self {
        Self::from_board(Numeric::SELECTED_BOARD)
    }

    /// Start a selected board powered off in the host adapter.
    #[cfg(not(all(feature = "segments", target_os = "none")))]
    pub fn with_segments(board: &'static BoardProfile) -> Self {
        Self::from_board(board)
    }

    fn from_board(board: &'static BoardProfile) -> Self {
        let speeds = board.speeds;
        let brightness_max = board.brightness_max().unwrap_or(0);
        let settings = Settings {
            brightness: brightness_max,
            favorite_level: (speeds.favorite_rpm.len() - 1) as u8,
            ..DEFAULTS
        };
        let io = Numeric::initial(
            Segments {
                #[cfg(not(all(feature = "segments", target_os = "none")))]
                board,
                usage: NumericUsage::initial(board.storage.filter),
            },
            board.pulses_per_rev,
        );
        Self::from_profile(io, settings, speeds, brightness_max)
    }
}

impl<B: Projection> Numeric<B> {
    pub(crate) fn initial(binding: B, pulses_per_rev: u32) -> Self {
        let config = binding.configuration();
        Self {
            binding,
            sensors: Measurements {
                pm: None,
                particles: link_service::Particles::default(),
                coarse: None,
                climate: None,
                last_climate_ms: 0,
            },
            motor: MotorState {
                open: false,
                stalled: false,
                backoff: false,
            },
            panel: PanelState {
                keys: [Press::Released; 2],
                display_enabled: config.brightness_limit.is_some(),
                wake_display: false,
                temperature_unit: 1,
                temperature_unit_requested: false,
                identify: link_service::Identify::OFF,
                identify_chirp: false,
            },
            image: None,
            extension_until: 0,
            demand: purifier_runtime::Demand::default(),
            telemetry: Telemetry::new(config.protocol, pulses_per_rev),
            event: None,
            reset_cause: 0,
            storage_fault: false,
            host_seen_ms: 0,
            curve_epoch: 0,
        }
    }
}

impl<B: Projection> Appliance<Numeric<B>> {
    pub(super) fn cycle_mode(&mut self) {
        let _ = purifier_core::panel::Effect::NextMode.apply(&mut self.ctl);
    }

    /// Whether there is a presentation surface for display preferences.
    #[must_use]
    pub fn has_display(&self) -> bool {
        self.io.brightness_limit().is_some()
    }

    /// Last contact level observed by the control pass.
    pub fn contact_open(&self) -> bool {
        self.io.motor.open
    }

    /// An opening cancels the last power request even with locked controls.
    pub fn contact(&mut self, open: bool) {
        if open && !self.io.motor.open {
            if self.indexed() {
                self.io.telemetry.filter_contact_opened = true;
            }
            if self.settings().power && self.reports_enabled() {
                self.io.event = Some((9, 3));
            }
            self.power(false);
        }
        self.io.motor.open = open;
    }

    /// Storage faults are independent of whether the user changed a setting.
    pub fn set_storage_fault(&mut self, failed: bool) {
        self.io.storage_fault = failed;
    }

    /// Dequeue the identify tone once, independently of the key-tone preference.
    pub fn take_identify_chirp(&mut self) -> bool {
        core::mem::take(&mut self.io.panel.identify_chirp)
    }

    /// Sets the reason captured while restoring the independent motor latch.
    pub fn set_reset_cause(&mut self, cause: u8) {
        self.io.reset_cause = cause;
    }

    /// Restore the motor inhibit before the first key sample or radio command.
    /// A release carried across reset is not a new local acknowledgement.
    pub fn restore_motor_latch(&mut self) {
        self.io.motor.stalled = true;
        self.io.panel.keys = [Press::Cancelled; 2];
        self.power(false);
    }

    /// The board retains this bit across warm resets, independently of settings.
    #[must_use]
    pub fn motor_latched(&self) -> bool {
        self.io.motor.stalled
    }

    /// Inhibit remote restarts until a local acknowledgement.
    pub fn stall(&mut self) {
        self.io.motor.stalled = true;
        self.power(false);
        if self.reports_enabled() {
            self.io.event = Some((9, 1));
        }
    }

    pub(super) fn power(&mut self, on: bool) {
        let power = on && !self.io.motor.open && !self.io.motor.stalled;
        let changed = power != self.settings().power;
        // An accepted operator request invalidates earlier conditional writes,
        // even when it repeats the current state.
        let _ = self.ctl.apply(Request::SetPower(power));
        self.power_effects(changed);
    }

    pub(super) fn power_effects(&mut self, changed: bool) {
        if changed {
            self.io.demand.invalidate();
            self.schedule_power_report(self.settings().power);
        }
        if !self.settings().power {
            self.io.panel.wake_display = false;
            for key in &mut self.io.panel.keys {
                if matches!(key, Press::Held { .. }) {
                    *key = Press::Cancelled;
                }
            }
        }
    }

    /// Frame completion time and valid PM2.5 in µg/m³. Polls do not renew the timestamp.
    pub fn particles(&mut self, pm: Option<(u64, u16)>) {
        self.io.demand.invalidate();
        self.io.sensors.pm = pm;
        self.io.sensors.particles = link_service::Particles::default();
        self.io.sensors.coarse = None;
    }

    /// Temperature in whole degrees C and relative humidity in percent.
    pub fn environment(&mut self, climate: Option<(i16, u8)>) {
        if climate.is_some() {
            self.io.sensors.last_climate_ms = self.io.telemetry.now_ms;
        }
        self.io.sensors.climate = climate;
    }
}
