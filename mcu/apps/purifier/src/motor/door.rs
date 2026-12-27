//! The 3H stops the clock on the rising edge of the opening contact.
//! The supervisor samples closure independently. A sustained opening cancels
//! the running request even if the control task stalls.
use super::{DEMAND_RPM, Door, Instant, Rpm, retained_state, status};
use core::sync::atomic::{
    AtomicBool,
    Ordering::{Acquire, Relaxed, Release},
};

// Product policy, independent of the immediate timer stop and the 50 ms
// close qualification. The original's response varies with its poll phase.
const CONFIRM_OPEN_MS: u64 = 250;
static CONFIRMED: AtomicBool = AtomicBool::new(false);
static CANCELLED: AtomicBool = AtomicBool::new(false);

#[derive(Default)]
pub(super) struct Opening {
    since: Option<Instant>,
    interrupted_run: bool,
}

impl Opening {
    pub(super) fn sample(&mut self, now: Instant, door: Door, running: bool) {
        if door != Door::Open {
            self.since = None;
            // A bouncing contact must not forget the interrupted run.
            if door == Door::Closed {
                self.interrupted_run = false;
                CONFIRMED.store(false, Relaxed);
            }
            return;
        }
        // A stall backoff has its own retry policy. Capture the drive
        // before the supervisor applies the first open-door inhibit.
        self.interrupted_run |= running;
        let since = *self.since.get_or_insert(now);
        if now.millis_since(since) >= CONFIRM_OPEN_MS && !CONFIRMED.swap(true, Relaxed) {
            if self.interrupted_run {
                retained_state::note_contact_stop();
                CANCELLED.store(true, Release);
            }
            status::wake();
        }
    }
}

pub(crate) fn door_confirmed_open() -> bool {
    CONFIRMED.load(Relaxed)
}

pub(super) fn requested() -> Option<Rpm> {
    if CANCELLED.load(Acquire) {
        return None;
    }
    Rpm::new(DEMAND_RPM.load(Relaxed))
}

/// Only the control task acknowledges the cancellation. Withdraw the old
/// speed first, including a request published concurrently with the opening.
pub(crate) fn take_contact_stop() -> bool {
    if !CANCELLED.load(Acquire) {
        return false;
    }
    DEMAND_RPM.store(0, Relaxed);
    CANCELLED.store(false, Release);
    true
}
