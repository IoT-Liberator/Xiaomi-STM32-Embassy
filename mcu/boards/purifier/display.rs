//! Initialization and external reset timing of an attached OLED panel.

/// Controller command sequence selected by a physical display attachment.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum DisplaySequence {
    /// SSD1327 with linear grayscale and RAM clear before enabling the display.
    Ssd1327Clear,
    /// SSD1327 with timed initialization and display offset before segment remap.
    Ssd1327OffsetThenRemap,
    /// SSD1327 with timed initialization and segment remap before display offset.
    Ssd1327RemapThenOffset,
    /// SSD1320 with RAM clear before enabling the display.
    Ssd1320Clear,
}

/// Startup contract of a physically routed display.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DisplayStartup {
    /// Controller initialization and brightness sequence.
    pub sequence: DisplaySequence,
    /// Reset-low time followed by settling time after release, both in milliseconds.
    pub reset_ms: (u64, u64),
}

#[allow(unused_macros)]
macro_rules! sequence {
    (SSD1327, Clear) => {
        $crate::boards::display::DisplaySequence::Ssd1327Clear
    };
    (SSD1327, OffsetThenRemap) => {
        $crate::boards::display::DisplaySequence::Ssd1327OffsetThenRemap
    };
    (SSD1327, RemapThenOffset) => {
        $crate::boards::display::DisplaySequence::Ssd1327RemapThenOffset
    };
    (SSD1320, Clear) => {
        $crate::boards::display::DisplaySequence::Ssd1320Clear
    };
}

#[allow(unused_imports)]
pub(super) use sequence;
