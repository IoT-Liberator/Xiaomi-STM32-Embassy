//! Commands from the control task to the single buzzer owner.
use embassy_futures::select::{Either, select};
use embassy_sync::{
    blocking_mutex::raw::CriticalSectionRawMutex, channel::Channel, signal::Signal,
};
use purifier_profiles::tone::Note;

/// Start a note sequence or silence the current one.
pub enum BeepRequest {
    /// Notes chosen by the tone policy for this output.
    Play(&'static [Note]),
    /// Stop immediately and discard queued notes.
    Silence,
}

/// An update stop cannot be displaced by queued key presses.
pub struct BuzzerRequests {
    notes: Channel<CriticalSectionRawMutex, &'static [Note], 4>,
    stop: Signal<CriticalSectionRawMutex, ()>,
}

impl Default for BuzzerRequests {
    fn default() -> Self {
        Self::new()
    }
}

impl BuzzerRequests {
    /// Start silent.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            notes: Channel::new(),
            stop: Signal::new(),
        }
    }

    /// Empty note sequences denote an event the speaker does not announce.
    pub fn request(&self, request: BeepRequest) {
        match request {
            BeepRequest::Play([]) => {}
            BeepRequest::Play(notes) => {
                let _ = self.notes.try_send(notes);
            }
            BeepRequest::Silence => {
                // Discard only requests preceding the stop. The update
                // acknowledgement may already be queued when we wake.
                while self.notes.try_receive().is_ok() {}
                self.stop.signal(());
            }
        }
    }

    /// Deliver requests to the speaker, which owns note timing.
    pub async fn drive(&self, mut apply: impl FnMut(BeepRequest)) -> ! {
        loop {
            let request = match select(self.stop.wait(), self.notes.receive()).await {
                Either::First(()) => BeepRequest::Silence,
                Either::Second(notes) => BeepRequest::Play(notes),
            };
            apply(request);
        }
    }
}
