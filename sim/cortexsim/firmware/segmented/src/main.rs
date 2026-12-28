//! CortexSim reset entry for the segmented purifier controls.
//! ../sim.x reserves the first SRAM word and sets the reset vector.
//! ../../../tests/segmented.rs seeds that word and tests the UART. The MIoT session has no update
//! handler. crates/miot-session/src/numeric.rs returns the command error.
//! In mcu/apps/purifier/src/, segment_keys.rs turns physical releases into
//! requests. See impl Appliance<SegmentPanel> in lib.rs for contact, stall,
//! power and the resulting motor clock. miot/telemetry.rs schedules reports.
//! In run(), particle_uart feeds PolledInputs independently of radio_uart.
//! Each board selects both ports. See registers.rs for TIM6 and the fan timer.
//! No transfer header, installer, loader entry, EEPROM writes or hardware target.
#![no_std]
#![no_main]
mod climate;
mod display;
mod radio;
mod registers;
#[path = "../../stm32f030/mod.rs"]
mod stm32f030;
use miot_session::Reports;
use purifier::{Appliance, PolledInputs};
#[cfg(feature = "mb4")]
use purifier_boards::MB4 as BOARD;
#[cfg(feature = "mb4a")]
use purifier_boards::MB4A as BOARD;
#[cfg(feature = "rmb1")]
use purifier_boards::RMB1 as BOARD;
use registers::{high, read, ticks, waveform};
use stm32f030::uart::Uart;

#[unsafe(no_mangle)]
pub extern "C" fn reset() -> ! {
    // Only the simulation peer seeds this word before execution.
    if read(0x2000_0000) != 0x53494d30 {
        halt();
    }
    run()
}

// Keep the marker check separate from the control loop. The per-byte
// radio parser and frame formatter share the same 8 KiB stack.
#[inline(never)]
fn run() -> ! {
    registers::clocks();
    registers::timer();
    waveform(BOARD.fan_clock, 0);
    for key in BOARD.keys {
        registers::input(key, true);
    }
    registers::input(BOARD.door, true);
    registers::input(BOARD.fg, false);
    if let Some(pin) = BOARD.particle_enable {
        registers::output(pin, true);
    }
    if let Some(pin) = BOARD.held_low {
        registers::output(pin, false);
    }
    let radio_uart = Uart::start(BOARD.radio_uart);
    let mut reply = radio::Reply::default();
    let particle_uart = Uart::start(BOARD.pms_uart);
    let mut state = Appliance::with_segments(&BOARD);
    let mut sensor = BOARD.climate.map(climate::Sensor::new);
    let mut panel = display::Transfer::default();
    let mut refresh = 0;
    let mut link = state.radio_link();
    let mut reports = Reports::new(&state);
    let mut now = 0u64;
    let mut previous = ticks();
    let mut inputs = PolledInputs::new(high(BOARD.fg));
    let mut hz = 0;
    loop {
        let tick = ticks();
        now += u64::from(tick.wrapping_sub(previous));
        previous = tick;
        inputs.particle_tx(
            now,
            |byte| particle_uart.try_send(byte),
            || particle_uart.transmit_complete(),
        );
        let byte = particle_uart.receive_checked().unwrap_or_else(|_| {
            inputs.particle_error();
            None
        });
        state.contact(high(BOARD.door));
        inputs.sample_particles(&mut state, now, byte);
        inputs.feedback(&mut state, now, high(BOARD.fg), hz != 0);
        state.sample_keys(now, BOARD.keys.map(|pin| !high(pin)));
        let demand = state.clock_hz(now, &mut inputs);
        if demand != hz {
            hz = demand;
            waveform(BOARD.fan_clock, hz);
        }
        if let Some(sensor) = sensor.as_mut() {
            sensor.step(now, &mut state);
        }
        if now >= refresh {
            panel.refresh(state.display());
            refresh = now + 50;
        }
        panel.step(BOARD.panel);
        reply.service(&radio_uart, &mut link, &mut reports, now, &mut state);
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
