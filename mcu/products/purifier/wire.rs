//! Host-testable MIIO bindings for the shared controls. A board supplies its own
//! hardware-specific capabilities and storage. No automatic OTA commands are issued.
use miio_device::profile::{Dialect, Field::ModelSpecific, ModelProperty, Profile};
use purifier_core::profile::SpeedProfile;

/// Air treatment fitted to the appliance, independent of the panel and UART map.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Treatment {
    /// Ionizer stage.
    pub ionizer: bool,
    /// Plasma stage.
    pub plasma: bool,
    /// UV lamp.
    pub uv: bool,
}

impl Treatment {
    /// Filtration without an additional treatment stage.
    pub const NONE: Self = Self {
        ionizer: false,
        plasma: false,
        uv: false,
    };
}

/// Independent radio, drive and controller contracts selected at registration.
/// See `calibration.rs` for the conversion of per-unit speeds to drive demand.
pub struct Product {
    /// Key shared with the board and transfer format.
    pub model: crate::Model,
    /// Artwork and controls of the selected panel.
    pub panel: crate::catalogue::Panel,
    /// Stock UART dialect.
    pub wire: Profile,
    /// Electrical drive and safety envelope, independent of wire units.
    pub motor: crate::motor::MotorProfile,
    /// Fitted stages. Their enable settings can change at runtime.
    pub treatment: Treatment,
    /// Nominal controller speeds.
    pub speeds: &'static SpeedProfile,
}

impl Product {
    /// MIIO 10:9 reports a whole-Hz command converted back to nominal RPM.
    /// Mapped target fields preserve the accepted RPM even when a timer
    /// truncates it. Neither encoding changes controller feedback.
    #[must_use]
    pub fn reported_target(&self, rpm: u16) -> u16 {
        use purifier_core::profile::Rpm;
        match self.wire.dialect {
            Dialect::V17 => Rpm::new(rpm).map_or(0, Rpm::whole_hz_rpm),
            Dialect::Mapped => rpm,
        }
    }

    /// Factory air-band properties. Only the original 13:8 encoding uses
    /// narrower middle bins. Neither field participates in motor control.
    #[must_use]
    pub fn reported_bands(
        &self,
        air: purifier_core::profile::AirSample,
    ) -> (Option<u8>, Option<u8>) {
        use purifier_core::{indicator, profile::coarse_band};
        let limits = if matches!(
            self.wire.field((13, 8)),
            Some(ModelSpecific(ModelProperty::PmBand))
        ) {
            [20, 35, 40, 55, 150]
        } else {
            indicator::AIR_QUALITY_PM25_LIMITS
        };
        let fine = air.pm25.map(|pm| indicator::band(pm, limits));
        let combined = if matches!(
            self.wire.field((3, 8)),
            Some(ModelSpecific(ModelProperty::Index))
        ) {
            fine.max(coarse_band(air.coarse).and_then(|b| u8::try_from(b).ok()))
        } else {
            fine
        };
        (combined, fine)
    }
}

#[cfg(product = "mb3")]
pub use crate::catalogue::controls::mb3::CONTROL as MB3;
#[cfg(product = "mb5")]
pub use crate::catalogue::controls::mb5::CONTROL as MB5;
#[cfg(product = "meb1")]
pub use crate::catalogue::controls::meb1::CONTROL as MEB1;
#[cfg(product = "vb4")]
pub use crate::catalogue::controls::vb4::CONTROL as VB4;
#[cfg(product = "za1")]
pub use crate::catalogue::controls::za1::CONTROL as ZA1;

/// Profile selected by the build's model.
#[must_use]
pub const fn product(model: crate::Model) -> &'static Product {
    model.control()
}
