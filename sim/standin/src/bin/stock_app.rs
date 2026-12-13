//! STAND-IN for the manufacturer's application of the STM32. Simulation only; never flash it.
//!
//! The real application is not in this repository and how it enters its bootloader is not
//! known (`docs/rust-rewrite/STOCK_BOOTLOADER.md`, question Q1). This image does what
//! `docs/MCU_UPDATE.md` hopes for and what the host model `MCU_APP_ENTERS` of
//! `tests/support/stm32_update/bootloader_model.h` does: it polls with `get_down` every 200 ms,
//! and when the reply offers `update_fw` it answers with a `result` line, writes the mode flag
//! the way section 4.1 measured it (erase sector 2, program 0x01), waits 200 ms and resets.
//! It does nothing else: no fan, no sensors, no properties.
#![no_std]
#![no_main]
#![allow(clippy::empty_loop)]

use standin::{
    FLAG, NVIC_ICER, VECTORS, Vector, delay, erase, idle, is_offer, now, program, receive, send,
    system_reset, tick, tick_start, uarts_start, unexpected, wr,
};

#[unsafe(link_section = ".vectors")]
#[used]
static TABLE: [Vector; VECTORS] = {
    let mut table = [Vector {
        handler: unexpected,
    }; VECTORS];
    table[0] = Vector { handler: stack_top };
    table[1] = Vector { handler: reset };
    table[15] = Vector { handler: tick };
    table
};

unsafe extern "C" {
    #[link_name = "_stack_top"]
    fn stack_top();
    /// Loads the stack pointer, which the bootloader does not (section 4.3), then calls `main`.
    fn reset();
}

core::arch::global_asm!(
    ".section .text.entry,\"ax\",%progbits",
    ".global reset",
    ".type reset,%function",
    ".thumb_func",
    "reset:",
    "ldr r0, =_stack_top",
    "mov sp, r0",
    "bl {main}",
    "b .",
    ".ltorg",
    main = sym main,
);

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    loop {}
}

extern "C" fn main() -> ! {
    // The bootloader leaves interrupt lines enabled; this image handles none of them.
    for index in 0..4 {
        wr(NVIC_ICER + 4 * index, u32::MAX);
    }
    uarts_start();
    tick_start();
    let mut line = [0u8; 64];
    loop {
        send(b"get_down\r");
        let start = now();
        let mut length = 0;
        while now().wrapping_sub(start) < 200 {
            match receive() {
                Some(b'\r') => {
                    if is_offer(&line[..length]) {
                        send(b"result \"ok\"\r");
                        erase(2);
                        program(FLAG, &[1]);
                        delay(200);
                        system_reset();
                    }
                    length = 0;
                }
                Some(byte) if length < line.len() => {
                    line[length] = byte;
                    length += 1;
                }
                Some(_) => {}
                None => idle(),
            }
        }
    }
}
