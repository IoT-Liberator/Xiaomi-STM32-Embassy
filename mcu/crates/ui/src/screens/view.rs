//! The values that screens show, in the words of the panel: mode, brightness, units, icons. The
//! firmware makes them from its own state.

/// The mode, shown as a symbol.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModeView {
    /// Sleep.
    Sleep,
    /// Manual level 1–3.
    Level(u8),
    /// Favorite and its level. Every level has the same symbol.
    Favorite(u8),
    /// Auto.
    Auto,
}

impl ModeView {
    /// The stock touch order: Sleep → 1 → 2 → 3 → Favorite → Auto → Sleep.
    pub const CYCLE: [Self; 6] = [
        Self::Sleep,
        Self::Level(1),
        Self::Level(2),
        Self::Level(3),
        Self::Favorite(0),
        Self::Auto,
    ];

    /// Name under the large symbol.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Sleep => "Sleep",
            Self::Level(1) => "Level 1",
            Self::Level(2) => "Level 2",
            Self::Level(_) => "Level 3",
            Self::Favorite(_) => "Favorite",
            Self::Auto => "Auto",
        }
    }

    /// Position in [`ModeView::CYCLE`].
    #[must_use]
    pub const fn index(self) -> usize {
        match self {
            Self::Sleep => 0,
            Self::Level(1) => 1,
            Self::Level(2) => 2,
            Self::Level(_) => 3,
            Self::Favorite(_) => 4,
            Self::Auto => 5,
        }
    }
}

/// The Wi-Fi icon at one moment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NetIcon {
    /// Not drawn.
    Hidden,
    /// Connected.
    Online,
    /// On the network without a controller: gray.
    Local,
    /// Not set up: gray, with an exclamation mark.
    Unprovisioned,
    /// Connecting: this many arcs lit, 0–3.
    Joining(u8),
}

/// Temperature unit on the main screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TempUnit {
    /// Degrees Celsius.
    #[default]
    Celsius,
    /// Degrees Fahrenheit.
    Fahrenheit,
}

impl TempUnit {
    /// Whole degrees in this unit from tenths of a degree Celsius, rounded half away from zero.
    #[must_use]
    pub fn from_tenths_c(self, tenths: i16) -> i16 {
        let tenths = i32::from(tenths);
        let scaled = match self {
            Self::Celsius => tenths,
            // °F × 10 = °C × 10 × 9 / 5 + 320; rounded once, at the end.
            Self::Fahrenheit => tenths * 9 / 5 + 320,
        };
        let whole = (scaled + if scaled < 0 { -5 } else { 5 }) / 10;
        i16::try_from(whole).unwrap_or(if whole < 0 { i16::MIN } else { i16::MAX })
    }
    pub(super) const fn suffix(self) -> &'static str {
        match self {
            Self::Celsius => "\u{b0}C",
            Self::Fahrenheit => "\u{b0}F",
        }
    }
}

/// What the bar on the right of the main screen measures.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarKind {
    /// The PM2.5 reading itself; the bar has no label.
    Pm25,
    /// PM1 demand with an explicitly configured curve.
    Pm1,
    /// Physical PM10 concentration.
    Pm10,
    /// Unitless coarse-particle index.
    Coarse,
    /// Gases.
    Tvoc,
}

/// What a populated bar shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BarView {
    /// Measurement represented by the bar.
    pub kind: BarKind,
    /// Lit segments of the bar, 1–4.
    pub lit: u8,
}

/// Functions that are switched on, shown beside the PM2.5 label.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Functions {
    /// Ionizer.
    pub ionizer: bool,
    /// Plasma.
    pub plasma: bool,
    /// UV lamp.
    pub uv: bool,
}

/// What the main screen shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MainView {
    /// PM2.5 in µg/m³, `None` without a reading.
    pub pm25: Option<u16>,
    /// The right-hand bar, when a measurement is available.
    pub bar: Option<BarView>,
    /// Mode.
    pub mode: ModeView,
    /// Wi-Fi icon.
    pub net: NetIcon,
    /// Child lock icon.
    pub lock: bool,
    /// Function icons.
    pub functions: Functions,
    /// Temperature, whole degrees of `temp_unit`.
    pub temp: Option<i16>,
    /// Unit of `temp`.
    pub temp_unit: TempUnit,
    /// Relative humidity, %.
    pub rh: Option<u8>,
    /// Seconds left of a commissioning window opened without a code (Matter mark and timer).
    pub window: Option<u32>,
}

/// Panel brightness steps as the back button cycles them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrightnessView {
    /// Panel off.
    Off,
    /// Low.
    Dim,
    /// Full.
    Bright,
}
