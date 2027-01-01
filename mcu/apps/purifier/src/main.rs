//! All purifier builds share this entry and Appliance in lib.rs.
//! Cortex-M0 boards use runtime/segments/mod.rs and the same motor demand logic.
//! xtask selects the product and passes its wiring to Cargo.
//! OLED builds select the physical drivers at compile time. The polling adapter
//! selects its board map in runtime/segments/mod.rs and links with segments.x.
//! The called entry passes through boot/slot_entry.rs before main. Every
//! linker map comes from build/linker.rs and the selected loader contract.
//! Every OLED board passes through runtime/ports.rs for startup and task ownership.
//! Every board uses `purifier_runtime::Cycle` and `MotorLoop::drive`.
//! Both motor adapters in motor/ enter crates/purifier-core/src/motor.rs.
//! MIIO requests enter `miio/mod.rs`, including GET 91:5 for the running
//! version. Register products in `mcu/products/purifier/registry.rs`.
#![no_std]
#![no_main]

/// The packer checks the exact selector before extracting loadable sections.
#[unsafe(no_mangle)]
static PURIFIER_MODEL: [u8; env!("PRODUCT").len()] =
    *env!("PRODUCT").as_bytes().as_array().unwrap();

/// A verified path exists to request another native transfer.
#[cfg(any(loader_entry = "call", loader_entry = "reset"))]
#[unsafe(no_mangle)]
static PURIFIER_HANDS_OVER: [u8; HANDS_OVER.len()] = *HANDS_OVER.as_bytes().as_array().unwrap();
#[cfg(any(loader_entry = "call", loader_entry = "reset"))]
const HANDS_OVER: &str = concat!(env!("PRODUCT"), " stock-loader");

#[cfg(execution = "cooperative")]
#[path = "runtime/segments/mod.rs"]
mod segments;
#[cfg(execution = "cooperative")]
#[path = "../../../boards/stm32f0-wiring/peripherals/mod.rs"]
mod stm32f030;

#[cfg(execution = "async_tasks")]
use defmt_rtt as _;
#[cfg(execution = "async_tasks")]
use embassy_executor::Spawner;
#[cfg(execution = "async_tasks")]
use purifier::MODEL;

#[cfg(execution = "async_tasks")]
mod boot;
#[cfg(execution = "async_tasks")]
mod health;
#[cfg(execution = "async_tasks")]
#[path = "motor/interrupt.rs"]
mod motor;
#[cfg(execution = "async_tasks")]
mod runtime;
#[cfg(execution = "async_tasks")]
mod sensors;
#[cfg(execution = "async_tasks")]
mod status;
#[cfg(execution = "async_tasks")]
mod storage;
#[cfg(execution = "async_tasks")]
mod ui;

#[cfg(execution = "async_tasks")]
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
    #[cfg(execution = "async_tasks")]
    boot::hard_fault();
    #[cfg(execution = "cooperative")]
    segments::stop();
}
