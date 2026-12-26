//! One firmware entry. The 3H runs separate peripheral tasks (`runtime/mb3.rs`).
//! Elite, 4, 4 Pro and Smartmi share the Ports loop (`runtime/ports.rs`).
//! Both schedules use `purifier_runtime::Cycle` and the motor task in `motor.rs`.
//! For control through the PWM registers see `motor.rs`. For the installed
//! version over MIIO see `crates/link-service/src/version.rs`. Model registration
//! starts at `crates/slot-image/src/product.rs`. Paths are relative to mcu/.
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
mod runtime;
mod status;
#[cfg(not(feature = "mb3"))]
use runtime::ports::MODEL;
#[cfg(not(feature = "mb3"))]
mod storage;

#[embassy_executor::main]
async fn main(spawner: Spawner) {
    #[cfg(feature = "mb3")]
    runtime::mb3::start(spawner);
    #[cfg(not(feature = "mb3"))]
    runtime::ports::start(spawner).await;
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
