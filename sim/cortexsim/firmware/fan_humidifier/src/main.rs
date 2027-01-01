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
use fan::products::{za3::PRODUCT as ZA3, za4::PRODUCT as ZA4, za5::PRODUCT as ZA5};
use humidifier::Humidifier;
use humidifier::products::ca4::PRODUCT as CA4;
use radio::Radio;
use registers::MAILBOX;
use smartmi_link::{Link, Reference, Reports};
use stm32f0_wiring::{Clocks, UartPins, UartTiming};

/// Resolve only the declared probe resources before the simulator selects a product.
macro_rules! resources {
    ($product:expr) => {
        const {
            match $product.resolve_resources() {
                Ok(plan) => plan,
                Err(_) => panic!("invalid probe resource plan"),
            }
        }
    };
}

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
            let reference = CA4.protocol.reference("0017").unwrap();
            serve(
                reference,
                &CA4.board.clocks,
                (CA4.board.radio_uart, resources!(CA4).radio),
                None,
                Humidifier::for_revision(&CA4, reference).unwrap(),
                Humidifier::elapse,
                ca4::sample,
            )
        }
        id @ (2..=4 | 8 | 9) => {
            let (product, version, plan) = match id {
                2 => (&ZA3, "0013", resources!(ZA3)),
                3 => (&ZA4, "0014", resources!(ZA4)),
                4 => (&ZA5, "0024", resources!(ZA5)),
                8 => (&ZA4, "0013", resources!(ZA4)),
                _ => (&ZA5, "0018", resources!(ZA5)),
            };
            serve(
                product.protocol.reference(version).unwrap(),
                &product.board.clocks,
                (product.board.radio_uart, plan.radio),
                Some(plan.capture),
                Fan::new(product),
                Fan::elapse,
                climate::sample,
            )
        }
        _ => panic!(),
    }
}

fn serve<A: decision::Simulated + storage::Settings>(
    reference: Reference,
    clocks: &Clocks,
    radio: (UartPins, UartTiming),
    channel: Option<fan_boards::TimerChannel>,
    mut appliance: A,
    advance: impl Fn(&mut A, u64),
    sample: impl Fn(&mut A),
) -> ! {
    assert!(appliance.protocol() == reference.protocol());
    let mut store = storage::Store::load(reference, &mut appliance);
    let mut link = Link::simulate(reference);
    let mut reports = Reports::new(&appliance);
    stm32f030::clocks(*clocks);
    let mut uart = Radio::start(radio.0, radio.1);
    let mut capture = capture::Capture::new(channel, clocks.prescaler(1_000_000));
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
            if !A::PANEL_INPUT {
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
