//! STAND-IN for the manufacturer's bootloader of the STM32. Simulation only; never flash it.
//!
//! It is a behavioural stand-in written from `docs/firmware/bootloaders.md` (sections
//! in brackets below), so that the update can be simulated where the real bootloader is not
//! available. It is not a copy, contains no code, data or text of the real one, and is not
//! compatible with it beyond what that document states. `sim/stock-bootloader/compare.rs` runs the same scenarios on both when the private capture is present and
//! compares what they do; `sim/standin/README.md` lists what is known to differ.
#![no_std]
#![no_main]
#![allow(clippy::empty_loop)]

use standin::{
    APP_VECTORS, FLAG, FLASH_END, NVIC_ISER, PRIMARY, STAGING, STAGING_BYTES, VECTORS, VTOR,
    Vector, copy, delay, erase, finish_transmission, flash_byte, idle, is_offer, now, program, rd,
    receive, receive_within, send, system_reset, tick, tick_interrupt_off, tick_start, uarts_start,
    unexpected, wr,
};

const SOH: u8 = 0x01;
const STX: u8 = 0x02;
const EOT: u8 = 0x04;
const ACK: u8 = 0x06;
const NAK: u8 = 0x15;
const CAN: u8 = 0x18;

unsafe extern "C" {
    static _stack_top: u8;
}

#[unsafe(link_section = ".vectors")]
#[used]
static TABLE: [Vector; VECTORS] = {
    let mut table = [Vector {
        handler: unexpected,
    }; VECTORS];
    table[0] = Vector { handler: stack_top };
    table[1] = Vector { reset };
    table[15] = Vector { handler: tick };
    table
};

// The first entry is the address of the top of the stack; the linker fills it in through this
// symbol's address. It is never called.
unsafe extern "C" {
    #[link_name = "_stack_top"]
    fn stack_top();
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    loop {}
}

fn word(address: u32) -> u32 {
    rd(address)
}

/// CRC of a slot (section 2): reflected 0xEDB88320, initial value 0, no final inversion, over
/// `[slot + 8, slot + length)`.
fn slot_crc(slot: u32, length: u32) -> u32 {
    let mut crc = 0u32;
    let mut address = slot + 8;
    while address < slot + length {
        crc ^= flash_byte(address) as u32;
        let mut bit = 0;
        while bit < 8 {
            crc = if crc & 1 != 0 {
                crc >> 1 ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
            bit += 1;
        }
        address += 1;
    }
    crc
}

/// Sectors 3 to 5: the primary slot.
fn erase_primary() {
    erase(3);
    erase(4);
    erase(5);
}

/// Erase sector 2 and program the flag byte to zero (sections 4.1 and 6).
fn clear_flag() {
    erase(2);
    program(FLAG, &[0]);
}

/// The length range the bootloader accepts for the primary slot (section 4.2).
fn primary_length_ok(length: u32) -> bool {
    (0x1000..0x7_4000).contains(&length)
}

/// The decision with the flag at zero (sections 3 and 4.2). Returns when the primary slot is to
/// be started; resets otherwise.
fn verify() {
    let staging_crc = word(STAGING);
    let staging_length = word(STAGING + 4);
    let mut check_primary = true;
    // A staging length beyond the flash of the part cannot be read, so it is treated as invalid
    // here; the real bound is 0x74000 (README, "Known differences").
    if word(PRIMARY) != staging_crc
        && staging_length > 0x1000
        && staging_length <= 0x7_4000
        && staging_length <= STAGING_BYTES
        && staging_crc != 0
        && slot_crc(STAGING, staging_length) == staging_crc
    {
        erase_primary();
        copy(PRIMARY, STAGING, staging_length);
        let length = word(PRIMARY + 4);
        if !primary_length_ok(length) {
            erase_primary();
            system_reset();
        }
        check_primary = slot_crc(PRIMARY, length) != word(PRIMARY);
    }
    if check_primary {
        let crc = word(PRIMARY);
        let length = word(PRIMARY + 4);
        // A CRC field of zero starts the image unchecked, whatever its length.
        let good = crc == 0
            || (primary_length_ok(length)
                && PRIMARY + length <= FLASH_END
                && slot_crc(PRIMARY, length) == crc);
        if !good {
            erase_primary();
            system_reset();
        }
    }
}

/// The state the application finds (section 4.3), then the call. Returning from it leads into
/// the update window (section 5.1).
fn hand_off() {
    tick_interrupt_off();
    // Interrupt lines 15, 57, 58 and 70 are left enabled. Nothing here raises them.
    wr(NVIC_ISER, 1 << 15);
    wr(NVIC_ISER + 4, 1 << (57 - 32) | 1 << (58 - 32));
    wr(NVIC_ISER + 8, 1 << (70 - 64));
    wr(VTOR, APP_VECTORS);
    // The stack pointer is not loaded from the application's table.
    // SAFETY: the slot was verified, or its CRC field is zero and the stock bootloader starts
    // it unchecked as well.
    let entry: extern "C" fn() = unsafe { core::mem::transmute(word(APP_VECTORS + 4) as usize) };
    entry();
}

enum Ended {
    /// End of transmission: the flag is cleared and the bootloader resets.
    Complete,
    /// Back to polling; the pass counter goes on.
    Aborted,
}

/// A failed wait for the start of a block, or an unexpected byte in its place (section 6).
/// Until the first block has arrived the receiver asks again after each one, and after 32 of
/// them falls back from CRC to checksum mode once. After that it waits in silence, and 32
/// failed waits end the transfer. Returns true when the receiver gives up.
fn failed_wait(failed: &mut u32, crc_mode: &mut bool, started: bool) -> bool {
    *failed += 1;
    if *failed < 32 {
        if !started {
            send(&[if *crc_mode { b'C' } else { NAK }]);
        }
        return false;
    }
    *failed = 0;
    if *crc_mode && !started {
        *crc_mode = false;
        send(&[NAK]);
        return false;
    }
    send(&[CAN, CAN, CAN]);
    true
}

/// The receiver of section 6. `offset` is where the next block goes in the staging slot; it
/// belongs to the session, not to the transfer, so a second transfer in one session is written
/// behind the first.
fn receive_image(offset: &mut u32) -> Ended {
    // Flag sector, staging sectors, then the flag byte is programmed with 0xFF: the order the
    // stock bootloader does it in.
    erase(2);
    erase(6);
    erase(7);
    program(FLAG, &[0xFF]);
    let mut crc_mode = true;
    let mut expected: u8 = 1;
    let mut failed = 0u32;
    let mut budget = 25u32;
    let mut cancels = 0u32;
    let mut started = false;
    let mut packet = [0u8; 2 + 128 + 2];
    send(b"C");
    loop {
        let start = receive_within(500);
        if start != Some(CAN) {
            cancels = 0;
        }
        match start {
            Some(SOH) => {}
            // 1024-byte blocks: nothing more is sent or written until a power cycle (the outcome
            // in the emulator; what a unit does is not known).
            Some(STX) => loop {
                let _ = receive();
            },
            Some(EOT) => {
                clear_flag();
                send(&[ACK]);
                finish_transmission();
                return Ended::Complete;
            }
            Some(CAN) => {
                cancels += 1;
                if cancels == 2 {
                    send(&[ACK]);
                    return Ended::Aborted;
                }
                continue;
            }
            _ => {
                if failed_wait(&mut failed, &mut crc_mode, started) {
                    return Ended::Aborted;
                }
                continue;
            }
        }
        let wanted = if crc_mode {
            packet.len()
        } else {
            packet.len() - 1
        };
        let mut have = 0;
        while have < wanted {
            match receive_within(500) {
                Some(byte) => {
                    packet[have] = byte;
                    have += 1;
                }
                None => break,
            }
        }
        if have < wanted {
            if failed_wait(&mut failed, &mut crc_mode, started) {
                return Ended::Aborted;
            }
            continue;
        }
        let data = &packet[2..130];
        let mut sum = 0u8;
        let mut crc = 0u16;
        for &byte in data {
            sum = sum.wrapping_add(byte);
            crc ^= (byte as u16) << 8;
            let mut bit = 0;
            while bit < 8 {
                crc = if crc & 0x8000 != 0 {
                    crc << 1 ^ 0x1021
                } else {
                    crc << 1
                };
                bit += 1;
            }
        }
        let good = packet[0] ^ packet[1] == 0xFF
            && if crc_mode {
                packet[130] == (crc >> 8) as u8 && packet[131] == crc as u8
            } else {
                packet[130] == sum
            };
        if !good {
            send(&[NAK]);
        } else if packet[0] == expected {
            // Nothing is written past the end of the flash (README, "Known differences").
            if *offset + 128 <= STAGING_BYTES {
                program(STAGING + *offset, data);
            }
            *offset += 128;
            expected = expected.wrapping_add(1);
            budget = 25;
            failed = 0;
            started = true;
            send(&[ACK]);
        } else if packet[0] == expected.wrapping_sub(1) {
            // A repeat of the block already acknowledged spends the error budget.
            budget -= 1;
            if budget == 0 {
                send(&[CAN, CAN, CAN]);
                return Ended::Aborted;
            }
            send(&[ACK]);
        } else {
            send(&[NAK]); // out of sequence: refused, without a limit
        }
    }
}

/// The update window (section 5): one hundred passes of poll, wait, pause.
fn window() -> ! {
    let mut offset = 0u32;
    let mut reply = [0u8; 0x800];
    let mut pass = 0;
    while pass < 100 {
        pass += 1;
        send(b"get_down\r");
        // The whole 100 ms are waited for, whatever arrives.
        let start = now();
        let mut length = 0;
        while now().wrapping_sub(start) < 100 {
            match receive() {
                Some(byte) if length < reply.len() => {
                    reply[length] = byte;
                    length += 1;
                }
                Some(_) => {}
                None => idle(),
            }
        }
        delay(105);
        if is_offer(&reply[..length]) {
            // 14 bytes and a line end; the wording after `result` is this stand-in's own.
            send(b"result \"start\"\r");
            if let Ended::Complete = receive_image(&mut offset) {
                system_reset();
            }
        }
    }
    clear_flag();
    system_reset()
}

/// Reset entry.
#[unsafe(no_mangle)]
unsafe extern "C" fn reset() -> ! {
    uarts_start();
    tick_start();
    delay(100);
    if flash_byte(FLAG) == 0 {
        verify();
        hand_off();
        // The application returned (section 5.1). The tick interrupt is off unless the
        // application switched it back on and selected this table again, so the first wait of
        // the window ends only then.
    }
    window()
}
