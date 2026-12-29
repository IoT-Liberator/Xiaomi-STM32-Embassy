//! All purifier builds share this entry and Appliance in lib.rs.
//! Cortex-M0 boards use runtime/segments/mod.rs and the same motor demand logic.
//! `apps/purifier/build.rs` resolves the Cargo feature
//! to a product. OLED builds use `cfg(hardware)`. The polling adapter
//! selects its board map in runtime/segments/mod.rs and links with segments.x.
//! The 3H loader enters through boot/slot_entry.rs before main. Its linker
//! map is boards/purifier-boards/memory.x. Other maps come from build.rs.
//! Every OLED board passes through runtime/ports.rs for startup and task ownership.
//! All OLED boards use `purifier_runtime::Cycle` and the motor task in `motor.rs`.
//! For control through the PWM registers see `motor.rs`. For the installed
//! version over MIIO see `crates/link-service/src/version.rs`. Model registration
//! starts at `crates/purifier-models/src/lib.rs`. Paths are relative to mcu/.
#![no_std]
#![no_main]

#[cfg(feature = "segments")]
#[path = "runtime/segments/mod.rs"]
mod segments;
#[cfg(feature = "segments")]
#[path = "../../../boards/stm32f0-wiring/peripherals/mod.rs"]
mod stm32f030;

#[cfg(feature = "board")]
use defmt_rtt as _;
#[cfg(feature = "board")]
use embassy_executor::Spawner;
#[cfg(feature = "board")]
use purifier::MODEL;

#[cfg(feature = "board")]
mod boot;
#[cfg(feature = "board")]
mod health;
#[cfg(feature = "board")]
mod motor;
#[cfg(all(feature = "board", not(hardware = "mb3")))]
mod note;
#[cfg(feature = "board")]
mod runtime;
#[cfg(feature = "board")]
mod sensors;
#[cfg(feature = "board")]
mod status;
#[cfg(feature = "board")]
mod storage;
#[cfg(feature = "board")]
mod ui;

#[cfg(feature = "board")]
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
    #[cfg(feature = "segments")]
    segments::stop();
    #[cfg(all(feature = "board", not(hardware = "mb3")))]
    purifier_boards::retained_state::fault(note::FAULT);
}
