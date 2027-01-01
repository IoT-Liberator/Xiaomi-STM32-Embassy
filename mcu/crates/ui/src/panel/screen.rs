use super::PanelUpdate;
use display_core::{BLACK, Brightness, Framebuffer, HEIGHT, Panel, ROW_BYTES, WIDTH, Window};

/// Rows compared and sent together.
const BAND_ROWS: u16 = 8;
const BANDS: usize = (HEIGHT / BAND_ROWS) as usize;

// Boot rendering shares thread mode with the verified EEPROM read. Leave
// 100 ms after each completed logo transfer for the other tasks. Only the
// logo is paced here. Status, gestures and alerts keep their usual cadence.
const LOGO_INTERVAL_MS: u64 = 100;

enum Schedule {
    InitializeAt(u64),
    Ready,
    NextLogoAt(u64),
}

/// An independent display consumer. Only one frame is kept even when the
/// transport uses DMA. Failed transfers invalidate the entire displayed image.
pub struct Screen {
    frame: Framebuffer,
    /// One hash per band of the picture on the panel. None: unknown, send it whole.
    sent: Option<[u32; BANDS]>,
    schedule: Schedule,
}

impl Default for Screen {
    fn default() -> Self {
        Self::new()
    }
}

impl Screen {
    /// Start with the first initialization due immediately.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            frame: Framebuffer::new(),
            sent: None,
            schedule: Schedule::InitializeAt(0),
        }
    }

    /// Draw a disposable copy. The control task can apply gestures and
    /// expire pairing while a transfer is pending or the display is offline.
    /// An init error delays from the start of the attempt, a frame error
    /// from transfer completion. Both delays are one second.
    ///
    /// # Errors
    /// The first transport error. No further I/O occurs until the next init.
    pub async fn tick<P: Panel>(
        &mut self,
        panel: &mut P,
        update: &mut PanelUpdate,
        clock_ms: impl Fn() -> u64,
    ) -> Result<(), P::Error> {
        const RETRY_MS: u64 = 1_000;
        let now = clock_ms();
        if let Schedule::InitializeAt(at) = self.schedule {
            if now < at {
                return Ok(());
            }
            self.schedule = Schedule::InitializeAt(now.saturating_add(RETRY_MS));
            panel.initialize(&mut self.frame).await?;
            self.schedule = Schedule::Ready;
        }
        let defer_logo = matches!(self.schedule, Schedule::NextLogoAt(at) if now < at);
        let (frame, logo) =
            update
                .ui
                .render_for_display(now, &update.status, &mut self.frame, defer_logo);
        if logo && defer_logo {
            return Ok(());
        }
        if let Err(e) = self.show(panel, frame.brightness).await {
            self.sent = None;
            self.frame.clear(BLACK);
            self.schedule = Schedule::InitializeAt(clock_ms().saturating_add(RETRY_MS));
            return Err(e);
        }
        self.schedule = if logo {
            Schedule::NextLogoAt(clock_ms().saturating_add(LOGO_INTERVAL_MS))
        } else {
            Schedule::Ready
        };
        Ok(())
    }

    async fn show<P: Panel>(&mut self, panel: &mut P, level: Brightness) -> Result<(), P::Error> {
        if level == Brightness::Off {
            self.sent = None;
        } else {
            let bands = self.bands();
            if let Some(area) = changed(self.sent.as_ref(), &bands) {
                panel.flush_window(&self.frame, area).await?;
                self.sent = Some(bands);
            }
        }
        // Wake only after the new pixels have arrived.
        panel.set_brightness(level).await
    }
    /// FNV-1a over each band: a few bytes of history instead of a second frame.
    fn bands(&self) -> [u32; BANDS] {
        let mut hashes = [0x811c_9dc5u32; BANDS];
        let bands = self
            .frame
            .bytes()
            .chunks_exact(ROW_BYTES * usize::from(BAND_ROWS));
        for (hash, band) in hashes.iter_mut().zip(bands) {
            for &b in band {
                *hash = (*hash ^ u32::from(b)).wrapping_mul(0x0100_0193);
            }
        }
        hashes
    }
}

/// Transfer only the span of changed bands. With no previous frame the
/// whole screen must be sent, including after a controller reset.
fn changed(sent: Option<&[u32; BANDS]>, now: &[u32; BANDS]) -> Option<Window> {
    let Some(sent) = sent else {
        return Some(Window::FULL);
    };
    let differs = |(a, b): (&u32, &u32)| a != b;
    let first = sent.iter().zip(now).position(differs)?;
    let last = sent.iter().zip(now).rposition(differs)?;
    let row = |band: usize| u16::try_from(band).unwrap_or(0) * BAND_ROWS;
    Window::from_pixels(0, row(first), WIDTH, row(last + 1 - first))
}
