//! CortexSim reset entry for the segmented purifier controls.
//! ../scenarios.rs seeds SRAM and tests the UART. The MIoT session has no update
//! handler. crates/miot-session/src/numeric.rs returns the command error.
//! BoardProfile::key_layout selects Controller::release behaviour.
//! No transfer header, installer, loader entry, EEPROM writes or hardware target.
#![no_std]
#![no_main]
mod climate;
mod display;
mod radio;
mod registers;
use miot_session::{Link, Reports};
use purifier::segmented::Controller;
#[cfg(feature = "mb4")]
use purifier_f0_boards::MB4 as BOARD;
#[cfg(feature = "mb4a")]
use purifier_f0_boards::MB4A as BOARD;
#[cfg(feature = "rmb1")]
use purifier_f0_boards::RMB1 as BOARD;
use registers::{high, read, ticks, waveform};

#[unsafe(no_mangle)]
pub extern "C" fn reset() -> ! {
    // Only the simulation peer seeds this word before execution.
    if read(0x2000_0000) != 0x53494d30 {
        halt();
    }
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
    let uart = radio::Radio::start(BOARD.radio_uart);
    let mut reply = radio::Reply::default();
    let pms = radio::Radio::start(BOARD.pms_uart);
    let mut parser = drv_pms::Parser::new();
    let mut state = Controller::new(&BOARD);
    let mut sensor = BOARD.climate.map(climate::Sensor::new);
    let mut panel = None;
    let mut refresh = 0;
    let mut link = Link::new(state.identity());
    let mut reports = Reports::new(&state);
    let mut now = 0u64;
    let mut previous = ticks();
    let mut last_sample = 0;
    let mut last_edge = 0;
    let mut edge = high(BOARD.fg);
    let mut hz = 0;
    let mut keys = [None; 2];
    loop {
        let tick = ticks();
        now += u64::from(tick.wrapping_sub(previous));
        previous = tick;
        state.contact(high(BOARD.door));
        for (i, key) in keys.iter_mut().enumerate() {
            if !high(BOARD.keys[i]) {
                key.get_or_insert(now);
            } else if let Some(start) = key.take()
                && now - start >= 30
            {
                state.release(i, now - start);
            }
        }
        if let Some(byte) = pms.receive()
            && let Some(frame) = parser.push(byte)
            && frame.error() == 0
        {
            state.particles(Some(frame.reported_pm25()));
            last_sample = now;
        }
        if now - last_sample > 5000 {
            state.particles(None);
        }
        let rising = high(BOARD.fg);
        if !edge && rising || hz == 0 {
            last_edge = now;
        }
        edge = rising;
        if hz != 0 && now - last_edge > 6000 {
            state.stall();
        }
        let demand = state.clock_hz();
        if demand != hz {
            hz = demand;
            waveform(BOARD.fan_clock, hz);
        }
        if let Some(sensor) = sensor.as_mut() {
            sensor.step(now, &mut state);
        }
        if now >= refresh {
            let current = state.display();
            if panel != Some(current) {
                display::show(BOARD.panel, current);
                panel = Some(current);
            }
            refresh = now + 50;
        }
        if !reply.sending(&uart) {
            reply.enqueue(match uart.receive() {
                Some(byte) => reports.receive(&mut link, byte, now, &mut state),
                None => link.poll(now),
            });
        }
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
