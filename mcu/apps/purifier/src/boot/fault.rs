//! OLED exceptions stop the drive before reporting the cause. The retained
//! record decides whether to reset or remain stopped. A missed supervisor
//! deadline takes the same path directly from the board's deadline driver.
use purifier_boards::retained_state::{fault, fault_with_diagnostics};
use purifier_core::boot::why;

#[defmt::panic_handler]
fn defmt_panic() -> ! {
    fault(why::PANIC)
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    // Omit source paths and format arguments from the firmware image.
    fault_with_diagnostics(why::PANIC, || defmt::error!("fault: panic"))
}

pub(crate) fn hard_fault() -> ! {
    fault_with_diagnostics(why::FAULT, || defmt::error!("fault: HardFault"))
}

// SAFETY: the runtime supplies the active exception number.
#[cortex_m_rt::exception]
unsafe fn DefaultHandler(irqn: i16) -> ! {
    fault_with_diagnostics(why::FAULT, || {
        defmt::error!("fault: unexpected interrupt {}", irqn)
    })
}
