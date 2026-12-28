//! SRAM-only CortexSim probe for the service 91 monitor. The simulated
//! peer supplies UART batches, the monotonic clock and an out-of-band grant.
//! There is no radio, GPIO, peripheral access or installation path here.
#![no_std]
#![no_main]

mod mailbox;

use core::ptr::{read_volatile, write_volatile};
use drv_pms::LengthCheck;
use mailbox::*;
use particle_diagnostics::{Monitor, Origin};
use purifier_models::{Hardware, Model};

fn read(address: u32) -> u32 {
    // SAFETY: all callers use aligned word offsets in the reserved mailbox.
    unsafe { read_volatile(address as *const u32) }
}

fn write(address: u32, value: u32) {
    // SAFETY: the peer is paused while this probe publishes a response.
    unsafe { write_volatile(address as *mut u32, value) }
}

#[unsafe(no_mangle)]
pub extern "C" fn reset() -> ! {
    if read(PERMIT) != MARKER || read(ACTION) != BOOT {
        halt()
    }
    let bytes = read(PROFILE).to_le_bytes();
    let id = core::str::from_utf8(&bytes).unwrap().trim_end_matches('\0');
    serve(id.parse().unwrap())
}

#[inline(never)]
fn serve(model: Model) -> ! {
    let board = model.hardware();
    let length = if board == Hardware::Mb3 {
        LengthCheck::LowByte
    } else {
        LengthCheck::BothBytes
    };
    let mut monitor = Monitor::new(length, purifier_boards::particle_recovery_ms(board));
    write(ACTION, 0);
    loop {
        let action = read(ACTION);
        if action == 0 {
            continue;
        }
        let mut bytes = [0; CAPACITY];
        let n = read(LENGTH) as usize;
        for (i, dst) in bytes[..n].iter_mut().enumerate() {
            // SAFETY: the payload fits the reserved region by construction.
            *dst = unsafe { read_volatile((BODY + i as u32) as *const u8) };
        }
        let at = u64::from(read(TIME_MS));
        let arg = read(ARG);
        let len = match action {
            GET => monitor.read(at, arg as u16, &mut bytes),
            SET => {
                let origin = match read(LOCAL_UNTIL) {
                    0 => Origin::Radio,
                    until => Origin::AuthorizedLocal {
                        until_ms: u64::from(until),
                    },
                };
                bytes[0] = monitor.write(at, origin, arg as u16, &bytes[..n]) as u8;
                1
            }
            RECEIVE => {
                if let Some(sample) = monitor.receive(at, &bytes[..n]) {
                    bytes[..2].copy_from_slice(&sample.pm25.to_le_bytes());
                    2
                } else {
                    0
                }
            }
            POLL => {
                let output = monitor.poll(at, arg & 1 != 0, arg & 2 != 0);
                bytes[0] = u8::from(output.enabled);
                let tx = output.write.as_ref().map_or(&[][..], |p| p.bytes());
                bytes[1..1 + tx.len()].copy_from_slice(tx);
                1 + tx.len()
            }
            TRANSMITTED => {
                monitor.transmitted(at, arg != 0);
                0
            }
            _ => halt(),
        };
        for (i, byte) in bytes[..len].iter().enumerate() {
            // SAFETY: the slice bounds keep writes in the reserved payload.
            unsafe { write_volatile((BODY + i as u32) as *mut u8, *byte) }
        }
        write(LENGTH, len as u32);
        write(ACTION, 0);
    }
}

fn halt() -> ! {
    loop {
        core::hint::spin_loop()
    }
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    halt()
}
