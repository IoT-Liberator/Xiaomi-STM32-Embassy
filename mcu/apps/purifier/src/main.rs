//! One application. Each board supplies its own wiring and update format.
#![no_std]
#![no_main]

use defmt_rtt as _;
use embassy_executor::Spawner;

mod health;
#[cfg(feature = "mb3")]
mod mb3;
mod motor;
#[cfg(not(feature = "mb3"))]
mod note;
#[cfg(not(feature = "mb3"))]
mod peripherals;
mod status;
#[cfg(not(feature = "mb3"))]
use peripherals::MODEL;
#[cfg(not(feature = "mb3"))]
mod storage;

#[embassy_executor::main]
async fn main(spawner: Spawner) {
    #[cfg(feature = "mb3")]
    mb3::start(spawner);
    #[cfg(not(feature = "mb3"))]
    peripherals::start(spawner).await;
}

// Reset MSP before entering Rust, even if a stack overflow caused the fault.
core::arch::global_asm!(
    ".section .HardFault.user,\"ax\",%progbits",
    ".global HardFault",
    ".type HardFault,%function",
    ".thumb_func",
    "HardFault:",
    "ldr r0, =_stack_start",
    "msr msp, r0",
    "ldr r0, ={halt}",
    "bx r0",
    ".ltorg",
    halt = sym hard_fault_halt,
);

#[unsafe(export_name = "__fault_hard_fault_halt")]
extern "C" fn hard_fault_halt() -> ! {
    #[cfg(feature = "mb3")]
    mb3::fault::hard_fault_halt();
    #[cfg(not(feature = "mb3"))]
    purifier_boards::start::fault(note::FAULT);
}
