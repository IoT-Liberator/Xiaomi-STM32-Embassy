//! Pass status and display requests from the control loop to the rendering task.
use crate::{Note, Overlay, Status, Ui};
use core::cell::RefCell;
use embassy_sync::{
    blocking_mutex::{
        Mutex,
        raw::{CriticalSectionRawMutex, RawMutex},
    },
    signal::Signal,
};

struct Pending<Q> {
    status: Option<Status>,
    qr: Option<Q>,
    identify: Option<u16>,
    input: bool,
    note: Option<Note>,
}

/// Coalesces display notifications from other tasks. Only the application
/// needs to know the link's type of pairing request.
pub struct Mailbox<Q, M: RawMutex = CriticalSectionRawMutex> {
    pending: Mutex<M, RefCell<Pending<Q>>>,
    changed: Signal<M, ()>,
}

impl<Q, M: RawMutex> Default for Mailbox<Q, M> {
    fn default() -> Self {
        Self::new()
    }
}

impl<Q, M: RawMutex> Mailbox<Q, M> {
    /// Start with no status or requests.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            pending: Mutex::new(RefCell::new(Pending {
                status: None,
                qr: None,
                identify: None,
                input: false,
                note: None,
            })),
            changed: Signal::new(),
        }
    }

    /// Notify the display of changed status. Does not extend the wake timer.
    pub fn publish(&self, status: Status) {
        let changed = self
            .pending
            .lock(|s| s.borrow_mut().status.replace(status) != Some(status));
        if changed {
            self.changed.signal(());
        }
    }

    /// Replace a pending code or window, including a request to hide it.
    pub fn qr(&self, request: Q) {
        self.pending.lock(|s| s.borrow_mut().qr = Some(request));
        self.changed.signal(());
    }

    /// Request identification. Zero seconds ends it.
    pub fn identify(&self, seconds: u16) {
        self.pending
            .lock(|s| s.borrow_mut().identify = Some(seconds));
        self.changed.signal(());
    }

    /// Wake after a local input.
    pub fn input(&self) {
        self.pending.lock(|s| s.borrow_mut().input = true);
        self.changed.signal(());
    }

    /// Request transient feedback.
    pub fn note(&self, note: Note) {
        self.pending.lock(|s| s.borrow_mut().note = Some(note));
        self.changed.signal(());
    }

    /// Wait for a producer to request a refresh.
    pub async fn changed(&self) {
        self.changed.wait().await;
    }

    /// Take one snapshot. Decode the request and perform all drawing outside
    /// the critical section. Retain the latest status between calls.
    pub fn apply(
        &self,
        ui: &mut Ui,
        now: u64,
        apply_qr: impl FnOnce(&mut Ui, Q),
    ) -> Option<Status> {
        let (status, qr, identify, input, note) = self.pending.lock(|s| {
            let mut s = s.borrow_mut();
            (
                s.status,
                s.qr.take(),
                s.identify.take(),
                core::mem::take(&mut s.input),
                s.note.take(),
            )
        });
        if let Some(request) = qr {
            apply_qr(ui, request);
        }
        if let Some(seconds) = identify {
            ui.identify(u32::from(seconds), now);
        }
        if input {
            ui.input(now);
        }
        if let Some(note) = note {
            ui.show(Overlay::Note(note), now);
        }
        status
    }
}
