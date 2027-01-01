//! All purifier builds share this entry and Appliance in lib.rs.
//! Cortex-M0 boards use runtime/cooperative/mod.rs and the same motor demand logic.
//! xtask selects the product and passes its wiring to Cargo.
//! OLED builds select the physical drivers at compile time. The polling adapter
//! selects its board map in runtime/cooperative/mod.rs and links with segments.x.
//! The called entry passes through boot/slot_entry.rs before main. Every
//! linker map comes from build/linker.rs and the selected loader contract.
//! Every OLED board passes through runtime/ports.rs for startup and task ownership.
//! Every board uses `purifier_runtime::Cycle` and `MotorLoop::drive`.
//! Follow motor/interrupt.rs for captured edges or motor/polled.rs for sampled
//! pins. Both adapters enter mcu/crates/purifier-core/src/motor.rs.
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

#[cfg(feature = "segments")]
#[path = "runtime/cooperative/mod.rs"]
mod cooperative;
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
#[path = "motor/interrupt.rs"]
mod motor;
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
    #[cfg(feature = "board")]
    boot::hard_fault();
    #[cfg(feature = "segments")]
    cooperative::stop();
}
