//! Thread-mode buzzer scheduling.
use embassy_futures::select::{Either, select};
use embassy_sync::{
    blocking_mutex::raw::CriticalSectionRawMutex, channel::Channel, signal::Signal,
};
use embassy_time::{Instant, Timer};
use purifier_core::beep::{BeepConfig, Beeper};

/// Requests for the board's buzzer.
pub enum BeepRequest {
    /// Start a short key tone.
    Chirp,
    /// Stop immediately and discard queued chirps.
    Silence,
}
/// A stop request has its own signal and cannot be displaced by queued chirps.
pub struct BuzzerRequests {
    chirps: Channel<CriticalSectionRawMutex, BeepRequest, 4>,
    control: Signal<CriticalSectionRawMutex, BeepRequest>,
}

impl Default for BuzzerRequests {
    fn default() -> Self {
        Self::new()
    }
}

impl BuzzerRequests {
    /// An idle buzzer with no pending requests.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            chirps: Channel::new(),
            control: Signal::new(),
        }
    }

    /// Enqueue a tone or request silence.
    pub fn request(&self, request: BeepRequest) {
        match request {
            BeepRequest::Chirp => {
                let _ = self.chirps.try_send(request);
            }
            _ => self.control.signal(request),
        }
    }
    fn apply(&self, beeper: &mut Beeper, request: BeepRequest) {
        let now = purifier_core::Instant::from_millis(Instant::now().as_millis());
        match request {
            BeepRequest::Chirp => beeper.chirp(now),
            BeepRequest::Silence => {
                while self.chirps.try_receive().is_ok() {}
                beeper.silence();
            }
        }
    }
    /// Run the common pattern scheduler, passing each logical output to the board.
    pub async fn drive(&self, config: BeepConfig, mut set: impl FnMut(bool)) -> ! {
        let mut beeper = Beeper::new(config);
        loop {
            while let Ok(request) = self.chirps.try_receive() {
                self.apply(&mut beeper, request);
            }
            if let Some(request) = self.control.try_take() {
                self.apply(&mut beeper, request);
            }
            let out = beeper.poll(purifier_core::Instant::from_millis(
                Instant::now().as_millis(),
            ));
            set(out.sounding);
            let incoming = async {
                match select(self.control.wait(), self.chirps.receive()).await {
                    Either::First(r) | Either::Second(r) => r,
                }
            };
            if let Some(next) = out.next {
                if let Either::First(request) =
                    select(incoming, Timer::at(Instant::from_millis(next.as_millis()))).await
                {
                    self.apply(&mut beeper, request);
                }
            } else {
                self.apply(&mut beeper, incoming.await);
            }
        }
    }
}

/// Last requested air-quality indication. Only the board maps a channel
/// and a duty percentage to the physical timers and colors.
pub struct IndicatorRequests {
    want: Signal<CriticalSectionRawMutex, (Option<u8>, u8)>,
}

impl Default for IndicatorRequests {
    fn default() -> Self {
        Self::new()
    }
}

impl IndicatorRequests {
    /// Initial state with no request pending.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            want: Signal::new(),
        }
    }

    /// Select a logical channel, or None to turn all channels off.
    pub fn show(&self, channel: Option<u8>, duty_pct: u8) {
        self.want.signal((channel, duty_pct));
    }

    /// Apply the most recent request whenever the board task can run.
    pub async fn drive(&self, mut show: impl FnMut(Option<u8>, u8)) -> ! {
        loop {
            let (channel, duty_pct) = self.want.wait().await;
            show(channel, duty_pct);
        }
    }
}
