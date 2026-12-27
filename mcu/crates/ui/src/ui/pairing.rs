//! The pairing pages of [`Ui`]: the QR code and the manual code with their time limit, and the
//! mark of a window that the host opened without a code. The firmware calls these for a request
//! of the ESP32.

use super::Ui;
use crate::fmt::Buf;
use crate::qr::{Qr, TooLarge};

/// Longest pairing window (protocol limit).
pub const QR_MAX_S: u32 = 900;

/// Why a pairing request was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QrRefused {
    /// The payload needs a larger QR version than the page has room for.
    TooLarge,
    /// The manual code is not 11 or 21 digits.
    BadCode,
}

impl From<TooLarge> for QrRefused {
    fn from(_: TooLarge) -> Self {
        Self::TooLarge
    }
}

#[derive(Clone)]
pub(super) struct Pairing {
    pub(super) qr: Qr,
    pub(super) manual: Buf<24>,
    pub(super) until_ms: u64,
    pub(super) code_page: bool,
}

impl Ui {
    /// Show the pairing QR and code for `timeout_s` (at most [`QR_MAX_S`]).
    ///
    /// # Errors
    /// [`QrRefused`] when the payload or the code cannot be drawn; nothing changes then.
    pub fn show_qr(
        &mut self,
        payload: &str,
        manual: &str,
        timeout_s: u32,
        now: u64,
    ) -> Result<(), QrRefused> {
        if !matches!(manual.len(), 11 | 21) || !manual.bytes().all(|b| b.is_ascii_digit()) {
            return Err(QrRefused::BadCode);
        }
        let qr = Qr::encode(payload)?;
        self.hide_qr();
        self.pairing = Some(Pairing {
            qr,
            manual: Buf::format(format_args!("{manual}")),
            until_ms: now.saturating_add(u64::from(timeout_s.min(QR_MAX_S)) * 1000),
            code_page: false,
        });
        Ok(())
    }

    /// Mark the main screen with the Matter sign and the time left of a window opened without
    /// a code, for `timeout_s` (at most [`QR_MAX_S`]). Replaces a QR shown.
    pub fn show_window(&mut self, timeout_s: u32, now: u64) {
        self.hide_qr();
        self.window_until = Some(now.saturating_add(u64::from(timeout_s.min(QR_MAX_S)) * 1000));
    }

    /// Seconds left of a window without a code, while it lasts.
    #[must_use]
    pub fn window_left(&self, now: u64) -> Option<u32> {
        self.window_until
            .filter(|&until| now < until)
            .map(|until| u32::try_from(until.saturating_sub(now).div_ceil(1000)).unwrap_or(0))
    }

    /// Hide the QR and wipe the payload and code, and the mark of a window without a code.
    pub fn hide_qr(&mut self) {
        self.wipe_pairing();
        self.window_until = None;
    }

    pub(super) fn wipe_pairing(&mut self) {
        if let Some(p) = self.pairing.as_mut() {
            p.qr = Qr::blank();
            p.manual = Buf::new();
        }
        self.pairing = None;
    }

    /// Whether the pairing pages are up.
    #[must_use]
    pub fn qr_shown(&self, now: u64) -> bool {
        self.pairing.as_ref().is_some_and(|p| now < p.until_ms)
    }

    /// A tap on the pairing page: switch between the QR and the large code.
    pub fn toggle_qr_page(&mut self) {
        if let Some(p) = self.pairing.as_mut() {
            p.code_page = !p.code_page;
        }
    }
}
