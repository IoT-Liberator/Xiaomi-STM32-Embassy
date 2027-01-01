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

/// Copyable operator state and telemetry for atomic numeric MIoT commands.
#[derive(Clone)]
pub struct Numeric {
    pub(super) board: Option<&'static BoardProfile>,
    #[cfg(any(feature = "board", test))]
    pub(crate) factory: Option<&'static crate::miio::factory::Configuration>,
    #[cfg(any(feature = "board", test))]
    pub(crate) factory_can_reset: bool,
    #[cfg(any(feature = "board", test))]
    pub(crate) factory_refuses_power: bool,
    pub(super) sensors: Measurements,
    pub(super) motor: MotorState,
    pub(super) panel: PanelState,
    pub(super) image: Option<(u32, u32)>,
    pub(super) extension_until: u64,
    pub(super) demand: purifier_runtime::Demand,
    pub(super) telemetry: Telemetry,
    pub(super) event: Option<(u16, u16)>,
    pub(super) usage: NumericUsage,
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
        #[cfg(all(feature = "segments", target_os = "none"))]
        {
            Self::SELECTED_BOARD
        }
        #[cfg(not(all(feature = "segments", target_os = "none")))]
        {
            match self.board {
                Some(board) => board,
                None => panic!("segment-only access"),
            }
        }
    }
    pub(crate) const fn protocol(&self) -> &'static purifier_profiles::numeric::ProtocolProfile {
        #[cfg(any(feature = "board", test))]
        if let Some(config) = self.factory {
            return config.protocol;
        }
        self.board().protocol
    }

    pub(crate) const fn brightness_limit(&self) -> Option<u8> {
        #[cfg(any(feature = "board", test))]
        if let Some(config) = self.factory {
            return config.brightness_limit;
        }
        self.board().brightness_max
    }

    pub(crate) const fn speeds(&self) -> &'static purifier_core::profile::SpeedProfile {
        #[cfg(any(feature = "board", test))]
        if let Some(config) = self.factory {
            return config.speeds;
        }
        self.board().speeds
    }

    pub(crate) const fn filter_lifetime(&self) -> purifier_core::filter::Lifetime {
        #[cfg(any(feature = "board", test))]
        if let Some(config) = self.factory {
            return config.filter_lifetime;
        }
        self.board().filter_lifetime
    }

    pub(crate) const fn has_climate(&self) -> bool {
        #[cfg(any(feature = "board", test))]
        if let Some(config) = self.factory {
            return config.has_climate;
        }
        self.board().pins.climate.is_some()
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
        let brightness_max = board.brightness_max.unwrap_or(0);
        let settings = Settings {
            brightness: brightness_max,
            favorite_level: (speeds.favorite_rpm.len() - 1) as u8,
            ..DEFAULTS
        };
        let io = Numeric::initial(
            Some(board),
            board.brightness_max,
            Telemetry::new(board.protocol, board.pulses_per_rev),
            NumericUsage::initial(board.storage.filter),
        );
        Self::from_profile(io, settings, speeds, brightness_max)
    }
}

impl Numeric {
    pub(crate) fn initial(
        board: Option<&'static BoardProfile>,
        brightness_max: Option<u8>,
        telemetry: Telemetry,
        usage: NumericUsage,
    ) -> Self {
        Self {
            board,
            #[cfg(any(feature = "board", test))]
            factory: None,
            #[cfg(any(feature = "board", test))]
            factory_can_reset: false,
            #[cfg(any(feature = "board", test))]
            factory_refuses_power: false,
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
                display_enabled: brightness_max.is_some(),
                wake_display: false,
                temperature_unit: 1,
                temperature_unit_requested: false,
                identify: link_service::Identify::OFF,
                identify_chirp: false,
            },
            image: None,
            extension_until: 0,
            demand: purifier_runtime::Demand::default(),
            telemetry,
            event: None,
            usage,
            reset_cause: 0,
            storage_fault: false,
            host_seen_ms: 0,
            curve_epoch: 0,
        }
    }
}

impl Appliance<Numeric> {
    /// Whether there is a presentation surface for display preferences.
    #[must_use]
    pub const fn has_display(&self) -> bool {
        self.io.brightness_limit().is_some()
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
