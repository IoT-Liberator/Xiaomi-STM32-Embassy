use display_core::{BLACK, Brightness, Framebuffer, Panel, Window};
use purifier_ui::{Status, Ui};

/// An independent display consumer. Only one frame is kept even when the
/// transport uses DMA. Failed transfers invalidate the entire displayed image.
pub struct Screen {
    /// UI state, also accepts input when the transport is offline.
    pub ui: Ui,
    frame: Framebuffer,
    sent: Option<u32>,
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
            // FNV-1a lets the screen skip identical frames with four bytes of history.
            let hash = self.frame.bytes().iter().fold(0x811c_9dc5u32, |h, &b| {
                (h ^ u32::from(b)).wrapping_mul(0x0100_0193)
            });
            if self.sent != Some(hash) {
                panel.flush_window(&self.frame, Window::FULL).await?;
                self.sent = Some(hash);
            }
        }
        // Wake only after the new pixels have arrived.
        panel.set_brightness(level).await
    }
}
