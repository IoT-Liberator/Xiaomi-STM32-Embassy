//! Sustained motor supervision qualifies the boot even when the radio is silent.
//! The drive cutoff runs independently in boards/purifier-boards/src/drivers/deadline.rs
//! or, with the polling adapter, in runtime/cooperative/boot.rs.
use purifier_boards::retained_state as record;
use purifier_core::boot::{GOOD_MS, HealthyGate, step};

use core::sync::atomic::{AtomicU32, Ordering};
use embassy_time::{Duration, Instant, Timer};

pub fn step() {
    purifier_boards::watchdog::feed();
}

static SUPERVISOR_PASSES: AtomicU32 = AtomicU32::new(0);
/// The supervisor must have made progress in each of these intervals.
const SLICE: Duration = Duration::from_millis(500);
/// Record a successfully fed supervisor deadline.
pub fn note_supervisor_pass() {
    SUPERVISOR_PASSES.fetch_add(1, Ordering::Relaxed);
}
/// Six consecutive slices with progress provide positive evidence of supervisor operation.
/// Once the first feed arms the deadline, a later stall ends in the fault stop
/// (docs/apps/purifier/motor-deadlines.md).
#[embassy_executor::task]
pub async fn healthy_task() {
    let mut gate = HealthyGate::new(SUPERVISOR_PASSES.load(Ordering::Relaxed));
    let mut fed = 0;
    let mut marked = None;
    let mut cleared = false;
    loop {
        Timer::after(SLICE).await;
        record::note_step(step::IDLE);
        // The watchdog gets its food only while both run: this executor and the supervisor.
        let passes = SUPERVISOR_PASSES.load(Ordering::Relaxed);
        if passes != fed {
            fed = passes;
            step();
        }
        if purifier_boards::debug_halt::debugger_attached() {
            // Attaching a probe clears it.
            purifier_boards::debug_halt::freeze_supervisor_timers_on_halt();
        }
        if let Some(since) = marked {
            if !cleared && Instant::now().duration_since(since) >= Duration::from_millis(GOOD_MS) {
                record::forget_late_stops();
                cleared = true;
            }
            continue;
        }
        if gate.slice(passes) {
            record::mark_healthy();
            marked = Some(Instant::now());
        }
    }
}
