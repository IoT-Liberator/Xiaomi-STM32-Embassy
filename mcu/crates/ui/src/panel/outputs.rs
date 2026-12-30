//! Commands from the control task to the single buzzer owner.
use embassy_futures::select::{Either, select};
use embassy_sync::{
    blocking_mutex::raw::CriticalSectionRawMutex, channel::Channel, signal::Signal,
};
use embassy_time::{Instant, Timer};
use purifier_core::beep::{BeepConfig, Beeper};
use purifier_profiles::tone::{KEY_CHIRP_MS, Note};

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

    /// Only a fixed PWM gate needs the chirp deadline in software.
    /// The output adapter returns true if the task must close that gate.
    pub async fn drive(&self, mut apply: impl FnMut(BeepRequest) -> bool) -> ! {
        let now = || purifier_core::Instant::from_millis(Instant::now().as_millis());
        let mut gate = Beeper::new(BeepConfig {
            chirp_ms: KEY_CHIRP_MS,
        });
        loop {
            let input = select(self.stop.wait(), self.notes.receive());
            let command = if let Some(end) = gate.poll(now()).next {
                match select(input, Timer::at(Instant::from_millis(end.as_millis()))).await {
                    Either::First(command) => command,
                    Either::Second(()) => {
                        gate.silence();
                        apply(BeepRequest::Silence);
                        continue;
                    }
                }
            } else {
                input.await
            };
            match command {
                Either::First(()) => {
                    gate.silence();
                    apply(BeepRequest::Silence);
                }
                Either::Second(notes) => {
                    if apply(BeepRequest::Play(notes)) {
                        gate.chirp(now());
                    }
                }
            }
        }
    }
}
