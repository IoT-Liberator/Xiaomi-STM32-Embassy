//! SSD1320 in horizontal addressing mode. The visible area starts at byte
//! column 16 of the controller's 80 byte columns. The board controls reset
//! and supplies the SPI mode, clock, and chip select timing.
#![no_std]
#![forbid(unsafe_code)]

use display_core::{BLACK, Brightness, Framebuffer, Interface, Panel, Window};

/// First byte column of the visible window.
pub const COLUMN_OFFSET: u8 = 16;
/// Contrast for a dim panel.
pub const CONTRAST_DIM: u8 = 0x50;
/// Contrast for a bright panel.
pub const CONTRAST_BRIGHT: u8 = 0xff;

const OFF: u8 = 0xae;
const ON: u8 = 0xaf;
const RAM: u8 = 0xa4;
const CONTRAST: u8 = 0x81;
const COLUMNS: u8 = 0x21;
const ROWS: u8 = 0x22;

/// Configuration for the 128 by 96 panel. Follow with the visible window,
/// a black frame and the display-on command.
pub const INIT: &[&[u8]] = &[
    &[0xfd, 0x12], // command interface enabled
    &[OFF],
    &[0x20, 0], // horizontal
    &[COLUMNS, COLUMN_OFFSET, 79],
    &[ROWS, 0, 95],
    &[0x25, 0], // normal addressing
    &[0xa1],    // segment remap
    &[0xa2, 0],
    &[RAM],
    &[0xa6],
    &[0xa8, 95], // multiplex
    &[0xad, 0x10],
    &[CONTRAST, 0xaf],
    &[0xbc, 0x1e],
    &[0xc0],
    &[0xd3, 0x80],
    &[0xd5, 0x11],
    &[0xd9, 0x72],
    &[0xda, 0x32],
    &[0xdb, 0x20],
    &[0xbf], // linear grayscale
];

/// A single controller. Owns the transport, never a second frame.
pub struct Ssd1320<I> {
    iface: I,
    brightness: Option<Brightness>,
}

impl<I: Interface> Ssd1320<I> {
    /// Wrap an interface after the board has released reset.
    pub const fn new(iface: I) -> Self {
        Self {
            iface,
            brightness: None,
        }
    }

    /// Inspect the transport.
    pub const fn interface(&self) -> &I {
        &self.iface
    }

    /// Last successfully applied setting.
    pub const fn brightness(&self) -> Option<Brightness> {
        self.brightness
    }

    /// Program the controller using the caller's framebuffer for the black frame.
    ///
    /// # Errors
    /// Stops at the first transfer error.
    pub async fn init(&mut self, frame: &mut Framebuffer) -> Result<(), I::Error> {
        self.brightness = None;
        for cmd in INIT {
            self.iface.command(cmd).await?;
        }
        frame.clear(BLACK);
        self.flush(frame).await?;
        self.iface.command(&[ON]).await
    }

    /// Send a whole frame.
    ///
    /// # Errors
    /// Stops at the first transfer error.
    pub async fn flush(&mut self, frame: &Framebuffer) -> Result<(), I::Error> {
        self.flush_window(frame, Window::FULL).await
    }

    /// Send a rectangle with the adjacent pixel included at odd boundaries.
    ///
    /// # Errors
    /// Stops at the first transfer error.
    pub async fn flush_window(
        &mut self,
        frame: &Framebuffer,
        area: Window,
    ) -> Result<(), I::Error> {
        let [x0, x1] = area.columns();
        let [y0, y1] = area.rows();
        self.iface
            .command(&[COLUMNS, COLUMN_OFFSET + x0, COLUMN_OFFSET + x1])
            .await?;
        self.iface.command(&[ROWS, y0, y1]).await?;
        area.write(&mut self.iface, frame).await
    }

    /// Apply contrast and power in panel order. A failed transfer invalidates
    /// the remembered setting so the next attempt sends the whole sequence.
    ///
    /// # Errors
    /// Stops at the first transfer error.
    pub async fn set_brightness(&mut self, level: Brightness) -> Result<(), I::Error> {
        if self.brightness == Some(level) {
            return Ok(());
        }
        self.brightness = None;
        if let Some(value) = level.levels(CONTRAST_DIM, CONTRAST_BRIGHT) {
            self.iface.command(&[ON]).await?;
            self.iface.command(&[CONTRAST, value]).await?;
            self.iface.command(&[RAM]).await?;
        } else {
            self.iface.command(&[OFF]).await?;
        }
        self.brightness = Some(level);
        Ok(())
    }
}

impl<I: Interface> Panel for Ssd1320<I> {
    type Error = I::Error;
    async fn initialize(&mut self, frame: &mut Framebuffer) -> Result<(), Self::Error> {
        self.init(frame).await
    }
    async fn flush_window(&mut self, frame: &Framebuffer, area: Window) -> Result<(), Self::Error> {
        self.flush_window(frame, area).await
    }
    async fn set_brightness(&mut self, level: Brightness) -> Result<(), Self::Error> {
        self.set_brightness(level).await
    }
}
