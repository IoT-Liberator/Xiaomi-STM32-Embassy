use display_core::{BLACK, Brightness, Framebuffer, HEIGHT, Panel, ROW_BYTES, WIDTH, Window};
use purifier_ui::{Status, Ui};

/// Rows compared and sent together.
const BAND_ROWS: u16 = 8;
const BANDS: usize = (HEIGHT / BAND_ROWS) as usize;

/// An independent display consumer. Only one frame is kept even when the
/// transport uses DMA. Failed transfers invalidate the entire displayed image.
pub struct Screen {
    /// UI state, also accepts input when the transport is offline.
    pub ui: Ui,
    frame: Framebuffer,
    /// One hash per band of the picture on the panel. None: unknown, send it whole.
    sent: Option<[u32; BANDS]>,
    // Some(t) requires initialization no earlier than t. None means online.
    init_at: Option<u64>,
}

impl Screen {
    /// Start with the first initialization due immediately.
    #[must_use]
    pub const fn new(ui: Ui) -> Self {
        Self {
            ui,
            frame: Framebuffer::new(),
            sent: None,
            init_at: Some(0),
        }
    }

    /// Process input before trying the panel, including during recovery.
    /// The caller sets the retry delay. A failed initialization delays from
    /// the tick start and a failed frame delays from transfer completion.
    ///
    /// # Errors
    /// The first transport error. No further I/O occurs until the next init.
    pub async fn tick<P: Panel>(
        &mut self,
        panel: &mut P,
        status: Option<&Status>,
        clock_ms: impl Fn() -> u64,
        retry_ms: u64,
        input: impl FnOnce(&mut Ui, &Status, u64),
    ) -> Result<(), P::Error> {
        let now = clock_ms();
        if let Some(st) = status {
            input(&mut self.ui, st, now);
        }
        if let Some(at) = self.init_at {
            // Pairing expiration and fault dismissal are independent of I/O.
            self.ui.maintain(now, status);
            if now < at {
                return Ok(());
            }
            self.init_at = Some(now.saturating_add(retry_ms));
            panel.initialize(&mut self.frame).await?;
            self.init_at = None;
        }
        if let Some(st) = status {
            let level = self.ui.render(now, st, &mut self.frame).brightness;
            if let Err(e) = self.show(panel, level).await {
                self.sent = None;
                self.frame.clear(BLACK);
                self.init_at = Some(clock_ms().saturating_add(retry_ms));
                return Err(e);
            }
        }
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

/// The rows from the first to the last band that differ. Slow panels take 44 ms for a whole frame,
/// and the other work of the loop waits for it.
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
