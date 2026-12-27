//! Panel-specific SSD1327 initialization and brightness settings.
use display_core::{Brightness, Interface};

use crate::{
    CMD_COLUMNS, CMD_CONTRAST, CMD_DISPLAY_OFF, CMD_DISPLAY_ON, CMD_ROWS, CONTRAST_BRIGHT,
    CONTRAST_DIM,
};

/// Timed start-up and contrast of the panels of Elite, 4 and 4 Pro.
/// The 3H has its own in `lib.rs`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Variant {
    /// Set display offset before segment remap.
    Elite,
    /// 4 and 4 Pro share their controller command set.
    Fourth,
}

const PREFIX: &[&[u8]] = &[
    &[CMD_DISPLAY_OFF],
    &[CMD_COLUMNS, 0, 63],
    &[CMD_ROWS, 0, 95],
    &[CMD_CONTRAST, 0x80],
    &[0xa1, 0],
];
const REMAP: &[u8] = &[0xa0, 0x42];
const OFFSET: &[u8] = &[0xa2, 0x60];
const SETTINGS: &[&[u8]] = &[
    &[0xa4],
    &[0xa8, 95],
    &[0xab, 1],
    &[0xb1, 0xa2],
    &[0xb3, 0],
    &[0xb6, 4],
    &[0xbe, 5],
    &[0xd5, 0x62],
    // Pulse widths for the 15 non-black gray levels.
    &[
        0xb8, 2, 4, 7, 11, 15, 19, 23, 28, 32, 37, 42, 47, 53, 58, 63,
    ],
];

impl Variant {
    /// Issue the configuration after board reset. Use a transport with a timer.
    ///
    /// # Errors
    /// Returns the first command error without continuing the sequence.
    pub async fn initialize<I: Interface>(self, bus: &mut I) -> Result<(), I::Error> {
        let geometry = match self {
            Self::Elite => [OFFSET, REMAP],
            Self::Fourth => [REMAP, OFFSET],
        };
        for packet in PREFIX.iter().chain(&geometry).chain(SETTINGS) {
            bus.command(packet).await?;
        }
        bus.delay_ms(10).await;
        bus.command(&[CMD_DISPLAY_ON]).await?;
        bus.command(&[0xcb]).await?;
        if self == Self::Fourth {
            bus.delay_ms(1).await;
        }
        Ok(())
    }

    /// Apply a logical brightness change. Always power down a dark panel to
    /// avoid leaving the previous pixels visible at minimum contrast.
    ///
    /// # Errors
    /// Returns the first command error.
    pub async fn set_brightness<I: Interface>(
        self,
        bus: &mut I,
        level: Brightness,
    ) -> Result<(), I::Error> {
        let contrast = match self {
            Self::Elite => level.levels(0x40, 0xff),
            Self::Fourth => level.levels(CONTRAST_DIM, CONTRAST_BRIGHT),
        };
        if let Some(value) = contrast {
            bus.command(&[CMD_DISPLAY_ON]).await?;
            bus.command(&[CMD_CONTRAST, value]).await
        } else {
            bus.command(&[CMD_DISPLAY_OFF]).await
        }
    }
}
