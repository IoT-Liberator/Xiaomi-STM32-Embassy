//! Packed 4-bit frames and transport for a 128 by 96 pixel grayscale display.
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
    /// Legacy 3H contrast values for callers of the original SSD1327 API.
    /// New drivers supply their own contrast values to [`Self::levels`].
    #[must_use]
    pub const fn contrast(self) -> Option<u8> {
        self.levels(0x10, 0x80)
    }

    /// Map the logical level to a driver's dim and bright contrast.
    #[must_use]
    pub const fn levels(self, dim: u8, bright: u8) -> Option<u8> {
        match self {
            Self::Off => None,
            Self::Dim => Some(dim),
            Self::Bright => Some(bright),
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

    /// Raise a pixel to `gray` unless it is lighter already. Outside the frame nothing happens.
    pub fn lighten(&mut self, x: u16, y: u16, gray: u8) {
        if let Some((index, high)) = Self::locate(x, y)
            && let Some(byte) = self.bytes.get_mut(index)
        {
            let (left, right) = (*byte >> 4, *byte & 0x0F);
            let g = gray.min(WHITE);
            *byte = if high {
                (left.max(g) << 4) | right
            } else {
                (left << 4) | right.max(g)
            };
        }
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

    /// Wait between initialization commands. Physical transports for panels
    /// with timed sequences provide an asynchronous timer. Untimed transports
    /// and recorders may use the default.
    async fn delay_ms(&mut self, _ms: u32) {}
}

/// Borrow the board's bus for one update, including any DMA transfers.
impl<I: Interface + ?Sized> Interface for &mut I {
    type Error = I::Error;
    async fn command(&mut self, bytes: &[u8]) -> Result<(), Self::Error> {
        (**self).command(bytes).await
    }
    async fn data(&mut self, bytes: &[u8]) -> Result<(), Self::Error> {
        (**self).data(bytes).await
    }
    async fn delay_ms(&mut self, ms: u32) {
        (**self).delay_ms(ms).await;
    }
}

/// Nonempty address range within the visible area. Both upper bounds are
/// inclusive. Each column spans a pair of pixels.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Window {
    columns: [u8; 2],
    rows: [u8; 2],
}

impl Window {
    /// Entire visible display.
    pub const FULL: Self = Self {
        columns: [0, 63],
        rows: [0, 95],
    };

    /// Clip to the display and round outwards to whole pixel pairs.
    /// Returns None for an empty or entirely off-panel region.
    #[must_use]
    pub fn from_pixels(x: u16, y: u16, width: u16, height: u16) -> Option<Self> {
        if width == 0 || height == 0 || x >= WIDTH || y >= HEIGHT {
            return None;
        }
        let last_x = x.saturating_add(width).min(WIDTH).saturating_sub(1);
        let last_y = y.saturating_add(height).min(HEIGHT).saturating_sub(1);
        Some(Self {
            columns: [u8::try_from(x / 2).ok()?, u8::try_from(last_x / 2).ok()?],
            rows: [u8::try_from(y).ok()?, u8::try_from(last_y).ok()?],
        })
    }

    /// Inclusive first and last byte columns, relative to the visible area.
    #[must_use]
    pub const fn columns(self) -> [u8; 2] {
        self.columns
    }

    /// Inclusive first and last rows.
    #[must_use]
    pub const fn rows(self) -> [u8; 2] {
        self.rows
    }

    /// Write one contiguous band, or the selected portion of each row. The
    /// frame stays borrowed until the final transfer completes.
    ///
    /// # Errors
    /// Returns the first transport error and skips the remaining data.
    pub async fn write<I: Interface>(
        self,
        iface: &mut I,
        frame: &Framebuffer,
    ) -> Result<(), I::Error> {
        if self == Self::FULL {
            return iface.data(frame.bytes()).await;
        }
        let [top, bottom] = self.rows.map(usize::from);
        let [left, right] = self.columns.map(usize::from);
        // Only FULL and from_pixels can construct a window. The row and column
        // ranges are bounded by the fixed frame dimensions.
        let start = top.saturating_mul(ROW_BYTES);
        let end = bottom.saturating_add(1).saturating_mul(ROW_BYTES);
        if let Some(band) = frame.bytes().get(start..end) {
            if self.columns == Self::FULL.columns {
                return iface.data(band).await;
            }
            for row in band.as_chunks::<ROW_BYTES>().0 {
                if let Some(part) = row.get(left..=right) {
                    iface.data(part).await?;
                }
            }
        }
        Ok(())
    }
}

/// A controller that borrows the application's only framebuffer.
/// Initialization may clear that buffer before the next render.
#[allow(async_fn_in_trait)]
pub trait Panel {
    /// Transfer error.
    type Error;
    /// Program the controller and clear the screen.
    async fn initialize(&mut self, frame: &mut Framebuffer) -> Result<(), Self::Error>;
    /// Send the selected portion of the frame.
    async fn flush_window(&mut self, frame: &Framebuffer, area: Window) -> Result<(), Self::Error>;
    /// Apply a logical brightness setting.
    async fn set_brightness(&mut self, level: Brightness) -> Result<(), Self::Error>;
}
