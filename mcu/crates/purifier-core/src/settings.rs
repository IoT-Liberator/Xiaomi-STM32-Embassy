//! What the user can set (power, mode, levels, lock, sound, brightness), the requests that change
//! it, and their limits. The host link, the panel and the settings memory use these types.

/// Operating mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Automatic mode follows PM2.5.
    Auto,
    /// Sleep mode uses its fixed speed.
    Sleep,
    /// Favorite mode uses the frequency of the favorite level.
    Favorite,
    /// Manual mode uses the fan level.
    Manual,
}
/// Requested settings, independent of safety interlocks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    /// Requested power state.
    pub power: bool,
    /// Requested operating mode.
    pub mode: Mode,
    /// Requested manual fan level.
    pub fan_level: u8,
    /// Requested favorite level.
    pub favorite_level: u8,
    /// Requested child lock state.
    pub child_lock: bool,
    /// Requested buzzer state.
    pub buzzer: bool,
    /// Requested display brightness.
    pub brightness: u8,
}

impl Settings {
    /// Start-up settings when no stored image is recognised. A reset can
    /// preserve the current power state where the product requires it.
    pub const FACTORY: Self = Self {
        power: false,
        mode: Mode::Auto,
        fan_level: FAN_LEVEL_MIN,
        favorite_level: 0,
        child_lock: false,
        buzzer: true,
        brightness: BRIGHTNESS_MAX,
    };
}

/// An absolute settings request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    /// Set power.
    SetPower(bool),
    /// Set the operating mode.
    SetMode(Mode),
    /// Set the manual fan level.
    SetFanLevel(u8),
    /// Set the favorite level.
    SetFavoriteLevel(u8),
    /// Set the favorite speed in RPM, on products with nominal speeds.
    SetFavoriteRpm(u16),
    /// Set the child lock.
    SetChildLock(bool),
    /// Set the buzzer.
    SetBuzzer(bool),
    /// Set display brightness.
    SetBrightness(u8),
}
/// Rejected settings request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reject {
    /// A requested value is outside the device range.
    OutOfRange,
}
/// Minimum manual fan level.
pub const FAN_LEVEL_MIN: u8 = 1;
/// Maximum manual fan level.
pub const FAN_LEVEL_MAX: u8 = 3;
/// Maximum favorite level.
pub const FAVORITE_LEVEL_MAX: u8 = 14;
/// Favorite speeds a request may name. The motor's supervisor narrows them to its own range.
pub const FAVORITE_RPM: core::ops::RangeInclusive<u16> = 200..=2300;
/// Maximum display brightness.
pub const BRIGHTNESS_MAX: u8 = 2;

/// Highest level in the extended numeric brightness encoding.
pub const EXTENDED_BRIGHTNESS_MAX: u8 = 8;
