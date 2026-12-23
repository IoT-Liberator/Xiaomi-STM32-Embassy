//! Simulation-only USART2 defmt transport. No GPIO is configured or claimed: the
//! simulator UART needs no pin mux. Never enabled in hardware builds.
use core::sync::atomic::{AtomicBool, Ordering};
use embassy_stm32::pac;

static TAKEN: AtomicBool = AtomicBool::new(false);
static mut STATE: critical_section::RestoreState = critical_section::RestoreState::invalid();
static mut ENCODER: defmt::Encoder = defmt::Encoder::new();

#[defmt::global_logger]
struct SimLogger;

fn send(bytes: &[u8]) {
    for &byte in bytes {
        while !pac::USART2.sr().read().txe() {}
        pac::USART2.dr().write(|w| w.set_dr(byte as u16));
    }
}

// SAFETY: the critical section and TAKEN serialize all encoder access; the
// restore state is saved until release and reentrant logging is rejected.
unsafe impl defmt::Logger for SimLogger {
    fn acquire() {
        // SAFETY: paired with release below, including on single-core targets.
        let state = unsafe { critical_section::acquire() };
        if TAKEN.swap(true, Ordering::Relaxed) {
            panic!("defmt logger re-entered");
        }
        // SAFETY: TAKEN and the critical section grant exclusive access.
        unsafe {
            STATE = state;
            (*core::ptr::addr_of_mut!(ENCODER)).start_frame(send);
        }
    }
    unsafe fn flush() {
        while !pac::USART2.sr().read().tc() {}
    }
    unsafe fn release() {
        // SAFETY: the logger is acquired and exclusively owns the encoder.
        unsafe { (*core::ptr::addr_of_mut!(ENCODER)).end_frame(send) };
        TAKEN.store(false, Ordering::Relaxed);
        // SAFETY: this is the state returned by the matching acquire.
        unsafe { critical_section::release(STATE) };
    }
    unsafe fn write(bytes: &[u8]) {
        // SAFETY: defmt calls write only while the logger is acquired.
        unsafe { (*core::ptr::addr_of_mut!(ENCODER)).write(bytes, send) };
    }
}

/// APB1 clock feeding USART2 once the clock tree is up (see `board_3h::init`).
const PCLK1_HZ: u32 = crate::clocks::PCLK1_HZ;
/// Nominal baud rate; the simulator sends at once, a real UART would need it.
const BAUD: u32 = 115_200;

/// Rounded divider (oversampling by 16).
const BRR: u16 = {
    let div = (PCLK1_HZ + BAUD / 2) / BAUD;
    assert!(div <= 0xFFFF);
    div as u16
};

/// Enable USART2 as a transmit-only log sink. Must run before the first log statement.
pub fn init() {
    pac::RCC.apb1enr().modify(|w| w.set_usart2en(true));
    pac::USART2.brr().write(|w| w.set_brr(BRR));
    pac::USART2.cr1().write(|w| {
        w.set_ue(true);
        w.set_te(true);
    });
}
