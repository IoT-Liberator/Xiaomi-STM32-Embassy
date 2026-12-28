//! What the firmware tells the screens: the state of the purifier and of its network. The
//! control loop fills in a [`Status`] and hands it to [`crate::Ui`] for each frame.

use crate::screens::{BrightnessView, Functions, ModeView, NetIcon};

/// Network state as drawn, from MIIO.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum NetUi {
    /// No answer yet.
    #[default]
    Unknown,
    /// Not configured.
    Unprovisioned,
    /// Waiting to be configured (icon blinks).
    Commissioning,
    /// Connecting or offline (arcs light up in turn).
    Connecting,
    /// On the network without a controller (gray icon).
    Local,
    /// Connected.
    Online,
    /// Firmware update.
    Updating,
}

/// A live measurement for the right-hand bar, with its own scale.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SecondaryReading {
    /// Physical PM10 concentration, µg/m³.
    Pm10(u16),
    /// Unitless coarse-particle index, 1–100.
    Coarse(u16),
    /// The gas sensor's unitless TVOC reading.
    Tvoc(u16),
}

/// The device state the screens show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Status {
    /// Power.
    pub powered: bool,
    /// Mode.
    pub mode: ModeView,
    /// PM2.5, µg/m³.
    pub pm25: Option<u16>,
    /// Temperature, whole degrees of `temp_unit`.
    pub temp: Option<i16>,
    /// Unit of `temp`.
    pub temp_unit: crate::screens::TempUnit,
    /// Relative humidity, %.
    pub rh: Option<u8>,
    /// Network.
    pub net: NetUi,
    /// Child lock.
    pub child_lock: bool,
    /// Filter door open.
    pub door_open: bool,
    /// Top cover open.
    pub cover_open: bool,
    /// Functions switched on.
    pub functions: Functions,
    /// Live secondary measurement. Without one, the bar follows PM2.5.
    pub secondary: Option<SecondaryReading>,
    /// Latched motor fault code.
    pub fault: Option<u8>,
    /// Update in progress, with the percentage when known.
    pub update: Option<Option<u8>>,
    /// Brightness setting.
    pub brightness: BrightnessView,
    /// Key sounds on (the back-button sound step names the state it switches to).
    pub sound: bool,
    /// The ESP32 has the MIIO extensions: the Matter steps exist (pairing request, Matter code).
    pub matter: bool,
    /// The ESP32 runs its original firmware: `restore` resets its network.
    pub original: bool,
    /// Optional cooperative Auto indication or one current source page.
    pub air: crate::panel::SourceView,
}

/// The Wi-Fi icon for a network state at time `now` (movement applied).
#[must_use]
pub fn net_icon(net: NetUi, now: u64) -> NetIcon {
    match net {
        NetUi::Unknown | NetUi::Updating => NetIcon::Hidden,
        NetUi::Unprovisioned => NetIcon::Unprovisioned,
        NetUi::Commissioning if now % 1_600 >= 400 => NetIcon::Hidden,
        NetUi::Connecting => NetIcon::Joining(u8::try_from(now / 400 % 4).unwrap_or(0)),
        NetUi::Local => NetIcon::Local,
        NetUi::Commissioning | NetUi::Online => NetIcon::Online,
    }
}
