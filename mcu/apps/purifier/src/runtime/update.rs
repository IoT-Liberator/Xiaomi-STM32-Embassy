//! Firmware update after a MIIO request. The application decides who receives
//! the bytes. The board owns flash access and reset. The board files below
//! live under `mcu/boards/purifier-boards/src/boot/`.
//!
//! `crates/link-service/src/host_link.rs` defines `HostLink::update_hold` and
//! `HostLink::handover_due`. In this directory, control.rs calls handover
//! after the last reply. Elite stops the motor
//! in ../motor/outputs.rs before starting the in-application receiver.
//!
//! | Hardware | Receiver | Board code | CortexSim test in sim/cortexsim/tests |
//! | --- | --- | --- | --- |
//! | 3H | Slot loader after reset | `update_entry.rs` | `update/slot_flag.rs` |
//! | Elite | Running application before reset | `receive.rs` | `update/receiver.rs` |
//! | 4, 4 Pro, Smartmi | Page-mark loader after reset | `loader.rs` | `update/page_mark.rs` |
//!
//! Run `cargo xtask sim --board <selector> --suite update` from mcu/.
//! `sim/cortexsim/tests/update/main.rs` selects the scenarios for each board.
//! For the reverse path from the slot loader to the 3H application, follow
//! the board's `handoff.rs` and `mcu/apps/purifier/src/boot/slot_entry.rs`.
use link_service::HostLink;

/// Select the installed receiver after the control task has sent its replies.
pub(super) async fn handover(link: &mut HostLink, uart: &mut impl embedded_io_async::Write) {
    #[cfg(hardware = "mb3")]
    slot_loader(link, uart).await;
    #[cfg(not(hardware = "mb3"))]
    {
        let _ = uart;
        start_receiver_if_ready(link, embassy_time::Instant::now().as_millis()).await;
    }
}

/// Give the last 3H reply a bounded time to drain before changing the boot flag.
#[cfg(hardware = "mb3")]
pub(crate) async fn slot_loader(link: &mut HostLink, uart: &mut impl embedded_io_async::Write) {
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
#[cfg(hardware = "meb1")]
pub(super) async fn start_receiver_if_ready(link: &HostLink, _: u64) {
    if link.update_hold() {
        crate::motor::stop_for_update().await;
        purifier_boards::receive::take_file();
    }
}

/// The 4, 4 Pro and Smartmi let their loader receive the file after reset.
#[cfg(not(any(hardware = "mb3", hardware = "meb1")))]
pub(super) async fn start_receiver_if_ready(link: &HostLink, now: u64) {
    if link.handover_due(now) {
        purifier_boards::loader::enter();
    }
}
