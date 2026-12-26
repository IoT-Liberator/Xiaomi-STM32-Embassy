//! A healthy boot needs sustained motor supervision. All models except Elite also need a host answer.
#[cfg(feature = "mb3")]
use purifier_boards::boot_attempt as record;
#[cfg(not(feature = "mb3"))]
use purifier_boards::start as record;
use purifier_core::boot::{GOOD_MS, HealthyGate, step};

pub fn step() {
    #[cfg(feature = "mb3")]
    purifier_boards::watchdog::feed();
    #[cfg(not(feature = "mb3"))]
    record::feed_watchdog();
}
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use embassy_time::{Duration, Instant, Timer};

static SUPERVISOR_PASSES: AtomicU32 = AtomicU32::new(0);
static HOST_ANSWERED: AtomicBool = AtomicBool::new(false);
/// The supervisor must have made progress in each of these intervals.
const SLICE: Duration = Duration::from_millis(500);
/// Without any answer from the host for this long after start-up, the boot counts as failed:
/// the fan stops and the MCU resets, so repeated failures reach the loader window, where the
/// stock ESP32 can install another image. The stock MCU resets after a few seconds without an
/// acknowledged `model`; this bound leaves room for an ESP32 that is still starting.
pub const HOST_ANSWER_BOUND: Duration = Duration::from_secs(60);
/// Record a successfully fed supervisor deadline.
pub fn note_supervisor_pass() {
    SUPERVISOR_PASSES.fetch_add(1, Ordering::Relaxed);
}
/// Record that the host acknowledged a MIIO line, or answered a poll.
pub fn note_host_answer() {
    HOST_ANSWERED.store(true, Ordering::Relaxed);
}
/// Six consecutive slices with progress provide positive evidence of supervisor operation.
/// Once the first feed arms the deadline, a later stall ends in the fault stop
/// (SUPERVISOR_DEADLINE.md). Models with an update window in their loader
/// wait for a host answer before clearing attempts. Elite receives the file in the application.
#[embassy_executor::task]
pub async fn healthy_task() {
    let start = Instant::now();
    let mut gate = HealthyGate::new(SUPERVISOR_PASSES.load(Ordering::Relaxed));
    let mut supervised = false;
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
        supervised = supervised || gate.slice(passes);
        let answered = cfg!(feature = "meb1") || HOST_ANSWERED.load(Ordering::Relaxed);
        if supervised && answered {
            record::mark_healthy();
            marked = Some(Instant::now());
            continue;
        }
        if !answered && start.elapsed() >= HOST_ANSWER_BOUND {
            #[cfg(feature = "mb3")]
            crate::mb3::fault::host_never_answered();
            #[cfg(not(feature = "mb3"))]
            record::fault(purifier_core::boot::why::NO_HOST);
        }
    }
}
