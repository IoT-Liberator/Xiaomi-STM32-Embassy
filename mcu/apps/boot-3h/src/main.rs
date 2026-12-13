//! Option-B placeholder: never package or flash. No logic until D2 and two reviews.
#![no_std]
#![no_main]
use board_3h as _;
use cortex_m_rt::entry;
// Device interrupt table (97 IRQs): keeps `.vector_table` at 452 bytes, which the 512-byte
// alignment of `APP_BASE` (0x0800_C200) can hold. The generic 240-IRQ table would need 1 KiB.
use stm32_metapac as _;
#[entry]
fn main() -> ! {
    loop {
        cortex_m::asm::wfi();
    }
}
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    loop {
        cortex_m::asm::wfi();
    }
}
