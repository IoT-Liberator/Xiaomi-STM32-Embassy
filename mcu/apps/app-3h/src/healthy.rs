//! Mark a boot healthy only after sustained supervisor progress and an answer from the host.
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use embassy_time::{Duration, Instant, Timer};

static SUPERVISOR_PASSES: AtomicU32 = AtomicU32::new(0);
static HOST_ANSWERED: AtomicBool = AtomicBool::new(false);
/// Placeholder until bench data establishes a suitable interval.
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
/// (SUPERVISOR_DEADLINE.md). The mark also waits for the host: an image that cannot talk to the
/// ESP32 must not clear its attempts, or the stock ESP32 could not replace it.
#[embassy_executor::task]
pub async fn healthy_task() {
    let start = Instant::now();
    let mut gate =
        board_3h::boot_attempt::HealthyGate::new(SUPERVISOR_PASSES.load(Ordering::Relaxed));
    let mut supervised = false;
    loop {
        Timer::after(SLICE).await;
        supervised = supervised || gate.slice(SUPERVISOR_PASSES.load(Ordering::Relaxed));
        let answered = HOST_ANSWERED.load(Ordering::Relaxed);
        if supervised && answered {
            #[cfg(not(feature = "mutant-healthy-never-marked"))]
            board_3h::boot_attempt::mark_healthy();
            return;
        }
        if !answered && start.elapsed() >= HOST_ANSWER_BOUND {
            crate::fault::host_never_answered();
        }
    }
}
