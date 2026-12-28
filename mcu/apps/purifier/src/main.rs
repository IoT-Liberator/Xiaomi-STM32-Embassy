//! OLED firmware entry. The 3C and 4 Lite simulation enters the same
//! Appliance via with_segments in lib.rs from sim/cortexsim/firmware/segmented/src/main.rs.
//! `apps/purifier/build.rs` resolves the Cargo feature
//! to a product, then sets `cfg(hardware)` for that product's board.
//! The 3H loader enters through boot/slot_entry.rs before main. Its linker
//! map is boards/purifier-boards/memory.x. Other maps come from build.rs.
//! Every OLED board passes through runtime/ports.rs for startup and task ownership.
//! All OLED boards use `purifier_runtime::Cycle` and the motor task in `motor.rs`.
//! For control through the PWM registers see `motor.rs`. For the installed
//! version over MIIO see `crates/link-service/src/version.rs`. Model registration
//! starts at `crates/purifier-models/src/lib.rs`. Paths are relative to mcu/.
#![no_std]
#![no_main]

use defmt_rtt as _;
use embassy_executor::Spawner;
use purifier::MODEL;

mod boot;
mod health;
mod motor;
#[cfg(not(hardware = "mb3"))]
mod note;
mod runtime;
mod sensors;
mod status;
mod storage;
mod ui;

#[embassy_executor::main]
async fn main(spawner: Spawner) {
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
    #[cfg(hardware = "mb3")]
    boot::fault::hard_fault_halt();
    #[cfg(not(hardware = "mb3"))]
    purifier_boards::retained_state::fault(note::FAULT);
}
