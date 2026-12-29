//! Run the actual appliance protocol and state on a simulated ARMv6-M core.
//! Only a simulated loader may start the probe. It has no actuator path.
#![no_std]
#![no_main]

mod boot;
mod ca4;
mod ca4_bus;
mod capture;
mod climate;
mod decision;
mod radio;
mod registers;
#[path = "../../../../../mcu/boards/stm32f0-wiring/peripherals/mod.rs"]
mod stm32f030;
mod storage;

use fan::Fan;
use fan_boards::{ZA3, ZA4, ZA5};
use humidifier::Humidifier;
use humidifier_boards::CA4;
use radio::Radio;
use registers::MAILBOX;
use smartmi_link::{Link, Reports, Revision};
use stm32f0_wiring::UartPins;

// Simulator-owned words above the RAM vectors. The host chooses the board
// before reset and advances the application clock independently of UART time.
const SELECTOR: *const u32 = MAILBOX as _;
const MILLIS: *const u32 = (MAILBOX + 4) as _;
const STATUS: *mut u32 = (MAILBOX + 8) as _;
const SAMPLE: *mut u32 = (MAILBOX + 12) as _;

#[unsafe(no_mangle)]
pub extern "C" fn probe() -> ! {
    // SAFETY: the runner reserves aligned words outside the stack in probe.x.
    match unsafe { SELECTOR.read_volatile() } {
        1 => {
            let revision = Revision::Ca4V17;
            serve(
                revision,
                CA4.radio_uart,
                None,
                Humidifier::for_revision(revision),
                Humidifier::elapse,
                ca4::sample,
            )
        }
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
                Some(board.timer_capture),
                Fan::new(board),
                Fan::elapse,
                climate::sample,
            )
        }
        _ => panic!(),
    }
}

fn serve<A: decision::Simulated + storage::Settings>(
    revision: Revision,
    pins: UartPins,
    channel: Option<fan_boards::TimerChannel>,
    mut appliance: A,
    advance: impl Fn(&mut A, u64),
    sample: impl Fn(&mut A),
) -> ! {
    assert!(appliance.model() == revision.model());
    let mut store = storage::Store::load(revision, &mut appliance);
    let mut link = Link::simulate(revision);
    let mut reports = Reports::new(&appliance);
    stm32f030::clocks();
    let mut uart = Radio::start(pins);
    let mut capture = capture::Capture::new(channel);
    let mut now = 0_u64;
    ca4_bus::reset();
    decision::reset_panel();
    registers::write(MAILBOX + 0x30, 0); // discard any pre-reset auxiliary request
    decision::observe(&mut appliance);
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
            decision::observe(&mut appliance);
            unsafe { SAMPLE.write_volatile(0) };
        }
        capture.poll();
        let local = decision::take_panel().and_then(|action| {
            if revision == Revision::Ca4V17 {
                return None;
            }
            store.before_panel(&mut appliance);
            appliance.panel_action(action)
        });
        let frame = match uart.receive() {
            Some(byte) => reports.receive(&mut link, byte, now, &mut appliance),
            None => link.poll(now),
        };
        decision::observe(&mut appliance);
        let accepted = frame
            .as_ref()
            .filter(|f| f.accepted_set())
            .map(|f| f.field_mask());
        // Preserve both edits if the final radio byte and a panel
        // gesture arrive during the same iteration.
        let edits = match (local, accepted) {
            (Some(a), Some(b)) => Some(a | b),
            _ => local.or(accepted),
        };
        store.observe(&mut appliance, edits);
        if let Some(frame) = frame {
            frame.send(&mut uart).unwrap();
        }
        boot::feed();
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
