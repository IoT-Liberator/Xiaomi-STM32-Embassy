//! Run the actual appliance protocol and state on a simulated ARMv6-M core.
//! No loader, interrupts or actuators.
#![no_std]
#![no_main]

mod ca4;
mod climate;
mod radio;
mod registers;

use fan::Fan;
use fan_boards::{ZA3, ZA4, ZA5};
use humidifier::Humidifier;
use humidifier_boards::CA4;
use radio::Radio;
use smartmi_f0_board::UartPins;
use smartmi_link::{Link, Properties, Reports, Revision};

// Simulator-owned words at the bottom of SRAM. The host chooses the board
// before reset and advances the application clock independently of UART time.
const SELECTOR: *const u32 = 0x2000_0000 as _;
const MILLIS: *const u32 = 0x2000_0004 as _;
const STATUS: *mut u32 = 0x2000_0008 as _;
const SAMPLE: *mut u32 = 0x2000_000c as _;

#[unsafe(no_mangle)]
pub extern "C" fn probe() -> ! {
    // SAFETY: the runner reserves aligned words outside the stack in probe.x.
    match unsafe { SELECTOR.read_volatile() } {
        1 => serve(
            Revision::Ca4V17,
            CA4.radio_uart,
            Humidifier::default(),
            |_, _| {},
            ca4::sample,
        ),
        id @ (2..=4 | 8 | 9) => {
            let (board, revision) = match id {
                2 => (&ZA3, Revision::Za3V13),
                3 => (&ZA4, Revision::Za4V14),
                4 => (&ZA5, Revision::Za5V24),
                8 => (&ZA4, Revision::Za4V13),
                _ => (&ZA5, Revision::Za5V18),
            };
            serve(
                revision,
                board.radio_uart,
                Fan::new(board),
                Fan::elapse,
                climate::sample,
            )
        }
        _ => panic!(),
    }
}

fn serve<A: Properties>(
    revision: Revision,
    pins: UartPins,
    mut appliance: A,
    advance: impl Fn(&mut A, u64),
    sample: impl Fn(&mut A),
) -> ! {
    assert!(appliance.model() == revision.model());
    let mut link = Link::simulate(revision);
    let mut reports = Reports::new(&appliance);
    let mut uart = Radio::start(pins);
    let mut now = 0_u64;
    // SAFETY: aligned, probe-owned status word in the reserved area.
    unsafe { STATUS.write_volatile(1) };
    loop {
        // SAFETY: aligned word written by the peer outside the stack.
        let tick = unsafe { MILLIS.read_volatile() };
        let elapsed = u64::from(tick.wrapping_sub(now as u32));
        if elapsed != 0 {
            advance(&mut appliance, elapsed);
            now += elapsed;
        }
        // SAFETY: the runner sets this aligned request word after supplying
        // a complete observation. Clearing it acknowledges consumption.
        if unsafe { SAMPLE.read_volatile() } == 1 {
            sample(&mut appliance);
            unsafe { SAMPLE.write_volatile(0) };
        }
        let frame = match uart.receive() {
            Some(byte) => reports.receive(&mut link, byte, now, &mut appliance),
            None => link.poll(now),
        };
        if let Some(frame) = frame {
            frame.send(&mut uart).unwrap();
        }
    }
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    // SAFETY: this word is reserved even if startup fails.
    unsafe { STATUS.write_volatile(0xdead) };
    loop {
        core::hint::spin_loop();
    }
}
