//! SSD1327 OLED panel on SPI2 (PINMAP rows PB12–PB15, PC6): 4-bit grayscale, 128×96 visible.
//!
//! The controller holds 128×128 pixels; the panel shows 96 rows of them. Two pixels share a
//! byte, the left one in the high nibble. The driver keeps a frame in RAM ([`Framebuffer`]) and
//! sends it whole: a full frame is 6144 bytes, under 10 ms at the stock SPI rate.
//!
//! The start-up sequence is the stock one except for the grayscale table: the stock table is
//! not applied by the panel either (the command carries 15 parameters), so the default linear
//! table (`B9`) is selected, which looks the same.
#![no_std]
#![forbid(unsafe_code)]
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]

mod variant;
pub use variant::Variant;

pub use display_core::{
    BLACK, Brightness, FRAME_BYTES, Framebuffer, HEIGHT, Interface, ROW_BYTES, WHITE, WIDTH, Window,
};

/// Display off (sleep).
pub const CMD_DISPLAY_OFF: u8 = 0xAE;
/// Display on.
pub const CMD_DISPLAY_ON: u8 = 0xAF;
/// Contrast, one parameter.
pub const CMD_CONTRAST: u8 = 0x81;
/// Column window, two parameters (in byte columns, 0–63).
pub const CMD_COLUMNS: u8 = 0x15;
/// Row window, two parameters (0–127).
pub const CMD_ROWS: u8 = 0x75;
/// Select the default linear grayscale table.
pub const CMD_DEFAULT_GRAY: u8 = 0xB9;

/// Start-up commands with their parameters, sent with the display off and before the first
/// frame. Values as stock: the 96 visible rows start at controller row 0x60 with COM split and
/// nibble remap (`A0 42`), multiplex 96, internal VDD. One change from stock: the oscillator runs
/// at its highest setting (`B3 F0`, stock `B3 00`), for the highest frame rate: fewer scan bands on
/// a camera, at a power cost that does not matter here.
pub const INIT: &[&[u8]] = &[
    &[CMD_DISPLAY_OFF],
    &[CMD_COLUMNS, 0x00, 0x3F],
    &[CMD_ROWS, 0x00, 0x5F],
    &[CMD_CONTRAST, CONTRAST_BRIGHT],
    &[0xA1, 0x00],
    &[0xA0, 0x42],
    &[0xA2, 0x60],
    &[0xA4],
    &[0xA8, 0x5F],
    &[0xAB, 0x01],
    &[0xB1, 0xA2],
    &[0xB3, 0xF0],
    &[0xB6, 0x04],
    &[0xBE, 0x05],
    &[0xD5, 0x62],
    &[CMD_DEFAULT_GRAY],
];

/// Contrast of the bright setting, as stock.
pub const CONTRAST_BRIGHT: u8 = 0x80;
/// Contrast of the dim setting, as stock.
pub const CONTRAST_DIM: u8 = 0x10;

/// The panel. The reset line is driven by the caller before [`Ssd1327::init`].
pub struct Ssd1327<I> {
    iface: I,
    brightness: Option<Brightness>,
}

impl<I: Interface> Ssd1327<I> {
    /// Wrap an interface. Nothing is sent.
    pub const fn new(iface: I) -> Self {
        Self {
            iface,
            brightness: None,
        }
    }

    /// The interface, for tests.
    pub const fn interface(&self) -> &I {
        &self.iface
    }

    /// Send the start-up sequence and a black frame. The display stays off until
    /// [`Ssd1327::set_brightness`].
    ///
    /// # Errors
    /// The first transfer error; the panel state is then unknown and `init` should be repeated
    /// after a reset.
    pub async fn init(&mut self) -> Result<(), I::Error> {
        self.brightness = None;
        for command in INIT {
            self.iface.command(command).await?;
        }
        // Black, a row at a time, so that no frame is kept for it.
        self.window(Window::FULL).await?;
        for _ in 0..HEIGHT {
            self.iface.data(&[0; ROW_BYTES]).await?;
        }
        Ok(())
    }

    async fn window(&mut self, area: Window) -> Result<(), I::Error> {
        let [x0, x1] = area.columns();
        let [y0, y1] = area.rows();
        self.iface.command(&[CMD_COLUMNS, x0, x1]).await?;
        self.iface.command(&[CMD_ROWS, y0, y1]).await
    }

    /// Send a whole frame.
    ///
    /// # Errors
    /// A transfer error.
    pub async fn flush(&mut self, frame: &Framebuffer) -> Result<(), I::Error> {
        self.flush_window(frame, Window::FULL).await
    }

    /// Send the byte-aligned window, skipping the gaps between narrow rows.
    ///
    /// # Errors
    /// Returns the first command or data transfer error.
    pub async fn flush_window(
        &mut self,
        frame: &Framebuffer,
        area: Window,
    ) -> Result<(), I::Error> {
        self.window(area).await?;
        area.write(&mut self.iface, frame).await
    }

    /// Switch the panel off, or on at a contrast. Sends nothing if the brightness is unchanged
    /// since the last successful call.
    ///
    /// # Errors
    /// A transfer error; the next call sends again.
    pub async fn set_brightness(&mut self, brightness: Brightness) -> Result<(), I::Error> {
        if self.brightness == Some(brightness) {
            return Ok(());
        }
        self.brightness = None;
        match brightness.levels(CONTRAST_DIM, CONTRAST_BRIGHT) {
            None => self.iface.command(&[CMD_DISPLAY_OFF]).await?,
            Some(contrast) => {
                self.iface.command(&[CMD_CONTRAST, contrast]).await?;
                self.iface.command(&[CMD_DISPLAY_ON]).await?;
            }
        }
        self.brightness = Some(brightness);
        Ok(())
    }

    /// Brightness last applied, `None` before the first or after a failed transfer.
    #[must_use]
    pub const fn brightness(&self) -> Option<Brightness> {
        self.brightness
    }
}

impl<I: Interface> display_core::Panel for Ssd1327<I> {
    type Error = I::Error;
    async fn initialize(&mut self, _: &mut Framebuffer) -> Result<(), Self::Error> {
        self.init().await
    }
    async fn flush_window(&mut self, frame: &Framebuffer, area: Window) -> Result<(), Self::Error> {
        self.flush_window(frame, area).await
    }
    async fn set_brightness(&mut self, level: Brightness) -> Result<(), Self::Error> {
        self.set_brightness(level).await
    }
}
