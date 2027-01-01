//! MIIO firmware updates. The receiver determines the handover and the
//! corresponding scenario in `sim/cortexsim/tests/update/`. Its `main.rs`
//! assigns those scenarios to boards. Flash access and reset live under
//! `mcu/boards/purifier-boards/src/boot/`.
//!
//! `mcu/crates/link-service/src/host_link.rs` defines `HostLink::update_hold`
//! and `HostLink::handover_due`. Here `radio/queued.rs` calls handover after the
//! last reply. Elite stops the motor in `../motor/outputs.rs` before receiving.
//!
//! | Hardware | Receiver | Board code | CortexSim test in sim/cortexsim/tests |
//! | --- | --- | --- | --- |
//! | 3H | Slot loader after reset | `update_entry.rs` | `update/slot_flag.rs` |
//! | Elite | Running application before reset | `receive.rs` | `update/receiver.rs` |
//! | 4, 4 Pro, Smartmi | Page-mark loader after reset | `loader.rs` | `update/page_mark.rs` |
//!
//! Run `cargo xtask sim --board <selector> --suite update` from mcu/.
//! For the reverse path from the slot loader to the 3H application, follow
//! the board's `handoff.rs` and `mcu/apps/purifier/src/boot/slot_entry.rs`.
use link_service::HostLink;

/// Run exactly the receiver selected by Target::boot() in purifier-profiles.
/// The slot loader must drain the UART before setting its request flag.
/// Give the last 3H reply a bounded time to drain before changing the boot flag.
#[cfg(update_receiver = "slot_flag")]
pub(super) async fn handover(link: &mut HostLink, uart: &mut impl embedded_io_async::Write) {
    use crate::motor::STANDSTILL;
    use core::sync::atomic::Ordering;
    use embassy_time::{Duration, Timer};

    // The supervisor wakes this task at standstill even when the host
    // sends no more bytes after requesting an update.
    link.observe_standstill(STANDSTILL.load(Ordering::Relaxed));
    if link.handover_due(embassy_time::Instant::now().as_millis()) {
        let _ = embassy_time::with_timeout(Duration::from_millis(60), uart.flush()).await;
        Timer::after(Duration::from_millis(5)).await;
        // The awaits above took time: decide on a fresh reading. A fan that
        // turns again delays the hand-over, by a second at most.
        let now_ms = embassy_time::Instant::now().as_millis();
        link.observe_standstill(STANDSTILL.load(Ordering::Relaxed));
        if link.handover_due(now_ms) {
            // No flush of the log here: a blocked log transport must not be able to
            // hold an accepted hand-over.
            defmt::info!("update: entering the stock update window");
            purifier_boards::update_entry::enter();
        }
    }
}

/// Elite must drop the motor supply before the receiver masks interrupts.
/// Only a verified file earns the loader mark.
#[cfg(update_receiver = "application")]
pub(super) async fn handover(link: &mut HostLink, _: &mut impl embedded_io_async::Write) {
    if link.update_hold() {
        crate::motor::stop_for_update().await;
        purifier_boards::receive::take_file();
    }
}

/// The 4, 4 Pro and Smartmi let their loader receive the file after reset.
#[cfg(update_receiver = "page_mark")]
pub(super) async fn handover(link: &mut HostLink, _: &mut impl embedded_io_async::Write) {
    let now = embassy_time::Instant::now().as_millis();
    if link.handover_due(now) {
        purifier_boards::loader::enter();
    }
}
