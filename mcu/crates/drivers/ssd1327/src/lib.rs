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

/// Visible width in pixels.
pub const WIDTH: u16 = 128;
/// Visible height in pixels.
pub const HEIGHT: u16 = 96;
/// Bytes in one row: two pixels per byte.
pub const ROW_BYTES: usize = 64;
/// Bytes in one frame.
pub const FRAME_BYTES: usize = ROW_BYTES * HEIGHT as usize;
/// Brightest gray level.
pub const WHITE: u8 = 15;
/// Darkest gray level (pixel off).
pub const BLACK: u8 = 0;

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

/// Panel brightness.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Brightness {
    /// Panel off.
    Off,
    /// Low contrast.
    Dim,
    /// Full contrast.
    Bright,
}

impl Brightness {
    /// Contrast value; `None` for off.
    #[must_use]
    pub const fn contrast(self) -> Option<u8> {
        match self {
            Self::Off => None,
            Self::Dim => Some(CONTRAST_DIM),
            Self::Bright => Some(CONTRAST_BRIGHT),
        }
    }
}

/// One frame of 128×96 pixels, 4 bits each, in the controller's byte order.
#[derive(Clone)]
pub struct Framebuffer {
    bytes: [u8; FRAME_BYTES],
}

impl Default for Framebuffer {
    fn default() -> Self {
        Self::new()
    }
}

impl Framebuffer {
    /// A black frame.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            bytes: [0; FRAME_BYTES],
        }
    }

    /// The frame as sent to the controller.
    #[must_use]
    pub const fn bytes(&self) -> &[u8; FRAME_BYTES] {
        &self.bytes
    }

    /// Fill the frame with one gray level (clamped to 0–15).
    pub fn clear(&mut self, gray: u8) {
        let g = gray.min(WHITE);
        self.bytes.fill((g << 4) | g);
    }

    /// Byte index and whether the pixel is the high nibble; `None` outside the frame.
    fn locate(x: u16, y: u16) -> Option<(usize, bool)> {
        if x >= WIDTH || y >= HEIGHT {
            return None;
        }
        let index = usize::from(y)
            .checked_mul(ROW_BYTES)?
            .checked_add(usize::from(x / 2))?;
        Some((index, x.is_multiple_of(2)))
    }

    /// Gray level of a pixel; `None` outside the frame.
    #[must_use]
    pub fn get(&self, x: u16, y: u16) -> Option<u8> {
        let (index, high) = Self::locate(x, y)?;
        let byte = *self.bytes.get(index)?;
        Some(if high { byte >> 4 } else { byte & 0x0F })
    }

    /// Set a pixel (gray clamped to 0–15). Outside the frame nothing happens; returns whether the
    /// pixel was inside.
    pub fn set(&mut self, x: u16, y: u16, gray: u8) -> bool {
        let Some((index, high)) = Self::locate(x, y) else {
            return false;
        };
        let Some(byte) = self.bytes.get_mut(index) else {
            return false;
        };
        let g = gray.min(WHITE);
        *byte = if high {
            (*byte & 0x0F) | (g << 4)
        } else {
            (*byte & 0xF0) | g
        };
        true
    }

    /// Fill a rectangle, clipped to the frame.
    pub fn fill_rect(&mut self, x: u16, y: u16, w: u16, h: u16, gray: u8) {
        let x_end = x.saturating_add(w).min(WIDTH);
        let y_end = y.saturating_add(h).min(HEIGHT);
        for py in y..y_end {
            for px in x..x_end {
                self.set(px, py, gray);
            }
        }
    }

    /// Copy a 4-bit pixmap (rows of `ceil(w / 2)` bytes, left pixel in the high nibble) to
    /// `(x, y)`, clipped to the frame. Returns `false` and draws nothing if `pixels` is shorter
    /// than `w × h` needs.
    pub fn blit(&mut self, x: u16, y: u16, w: u16, h: u16, pixels: &[u8]) -> bool {
        let stride = usize::from(w.div_ceil(2));
        if stride
            .checked_mul(usize::from(h))
            .is_none_or(|need| pixels.len() < need)
        {
            return false;
        }
        for row in 0..h {
            for col in 0..w {
                let index = usize::from(row)
                    .checked_mul(stride)
                    .and_then(|start| start.checked_add(usize::from(col / 2)));
                let Some(byte) = index.and_then(|i| pixels.get(i)) else {
                    continue;
                };
                let gray = if col.is_multiple_of(2) {
                    byte >> 4
                } else {
                    byte & 0x0F
                };
                if let (Some(px), Some(py)) = (x.checked_add(col), y.checked_add(row)) {
                    self.set(px, py, gray);
                }
            }
        }
        true
    }
}

/// Bytes to the controller: commands with D/C low, frame data with D/C high, each call one
/// chip-select period.
#[allow(
    async_fn_in_trait,
    reason = "used on a single-threaded executor; no Send bound is needed"
)]
pub trait Interface {
    /// Transfer error.
    type Error;
    /// Send a command byte followed by its parameters.
    async fn command(&mut self, bytes: &[u8]) -> Result<(), Self::Error>;
    /// Send display data.
    async fn data(&mut self, bytes: &[u8]) -> Result<(), Self::Error>;
}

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
        self.window().await?;
        for _ in 0..HEIGHT {
            self.iface.data(&[0; ROW_BYTES]).await?;
        }
        Ok(())
    }

    async fn window(&mut self) -> Result<(), I::Error> {
        self.iface.command(&[CMD_COLUMNS, 0x00, 0x3F]).await?;
        self.iface.command(&[CMD_ROWS, 0x00, 0x5F]).await
    }

    /// Send a whole frame.
    ///
    /// # Errors
    /// A transfer error.
    pub async fn flush(&mut self, frame: &Framebuffer) -> Result<(), I::Error> {
        self.window().await?;
        self.iface.data(frame.bytes()).await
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
        match brightness.contrast() {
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
