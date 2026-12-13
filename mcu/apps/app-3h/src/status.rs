//! Supervisor state published to the thread-mode tasks.
//!
//! One atomic word (`link_service::status_word`) carries the current level of each reported
//! condition and a sticky flag per condition, set when the level becomes asserted and cleared
//! when the link task takes it. A door that opens and closes again between two looks of the
//! link task is therefore still seen. Every change of a level also wakes the link task.
use core::sync::atomic::{AtomicU32, Ordering};
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, signal::Signal};
use link_service::{SupervisorLevels, status_word};
use purifier_core::{Door, StallState};

static WORD: AtomicU32 = AtomicU32::new(0);
static CHANGED: Signal<CriticalSectionRawMutex, ()> = Signal::new();

/// The reportable part of one supervisor step.
pub fn levels(door: Door, stall: StallState) -> SupervisorLevels {
    SupervisorLevels {
        door_open: door == Door::Open,
        stall_backoff: matches!(stall, StallState::Backoff { .. }),
        latched: matches!(stall, StallState::Latched),
    }
}

/// What the link task gets from [`take`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Taken {
    /// Levels at the time of the call.
    pub now: SupervisorLevels,
    /// Conditions that became asserted since the previous call.
    pub seen: SupervisorLevels,
}

/// Supervisor side: publish the levels of the step just taken.
pub fn publish(levels: SupervisorLevels) {
    if cfg!(feature = "mutant-door-pulse-dropped") {
        // Simulation mutant: the levels alone, read by the link task whenever it next runs.
        WORD.store(status_word::levels_only(levels), Ordering::Relaxed);
        return;
    }
    let mut previous = WORD.load(Ordering::Relaxed);
    // The link task clears the flags concurrently, so the update is a compare-and-swap loop.
    while let Err(actual) = WORD.compare_exchange_weak(
        previous,
        status_word::published(previous, levels),
        Ordering::Relaxed,
        Ordering::Relaxed,
    ) {
        previous = actual;
    }
    if status_word::level_changes(previous, levels) {
        CHANGED.signal(());
    }
}

/// Link side: the current levels and the conditions that became asserted since the previous call.
pub fn take() -> Taken {
    let mut word = WORD.load(Ordering::Relaxed);
    while let Err(actual) = WORD.compare_exchange_weak(
        word,
        status_word::taken(word),
        Ordering::Relaxed,
        Ordering::Relaxed,
    ) {
        word = actual;
    }
    Taken {
        now: status_word::now(word),
        seen: status_word::seen(word),
    }
}

/// Wake the link when standstill changes.
pub fn wake() {
    CHANGED.signal(());
}

/// Link side: completes when a level has changed since the previous completion.
pub async fn changed() {
    CHANGED.wait().await;
}
