//! Polled Cortex-M0 runtime. The application starts at the same reset
//! vector in the packed transfer and on CortexSim. See segments.x for the
//! loader boundary, boot.rs for exception routing and independent cutoff.
//! Appliance owns settings and demand. Radio and display send at most one
//! byte per pass so the next contact and feedback samples never wait on TX.
mod boot;
mod climate;
mod display;
mod radio;
mod registers;
mod settings;

use crate::stm32f030::uart::Uart;
use miot_session::Reports;
use purifier::{Appliance, PolledInputs};
#[cfg(feature = "mb4")]
use purifier_boards::MB4 as BOARD;
#[cfg(feature = "mb4a")]
use purifier_boards::MB4A as BOARD;
#[cfg(feature = "rmb1")]
use purifier_boards::RMB1 as BOARD;
use purifier_profiles::tone::{KEY_CHIRP_HZ, KEY_CHIRP_MS};
use registers::{high, ticks, waveform};

#[unsafe(no_mangle)]
static PURIFIER_MODEL: [u8; env!("PRODUCT").len()] =
    *env!("PRODUCT").as_bytes().as_array().unwrap();

#[inline(never)]
fn run() -> ! {
    registers::clocks();
    boot::route_vectors();
    let (mut latched, reset_cause) = boot::restore_motor_latch();
    registers::timer();
    waveform(BOARD.fan_clock, 0);
    waveform(BOARD.buzzer, 0);
    let mut chirp_end = None;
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
    let mut radio_uart = radio::buffered(Uart::start(BOARD.radio_uart));
    let particle_uart = Uart::start(BOARD.pms_uart);
    let mut state = Appliance::with_segments(&BOARD);
    state.set_reset_cause(reset_cause);
    if latched {
        state.restore_motor_latch();
    }
    let mut sensor = BOARD.climate.map(climate::Sensor::new);
    let mut panel = display::Transfer::default();
    let mut settings = settings::Memory::new(&BOARD);
    let mut refresh = 0;
    let mut link = state.radio_link();
    let mut reports = Reports::new(&state);
    let mut now = 0u64;
    let mut previous = ticks();
    let mut inputs = PolledInputs::new(high(BOARD.fg));
    let mut hz = 0;
    let mut image = boot::ImageCheck::new();
    boot::arm();
    loop {
        let tick = ticks();
        now += u64::from(tick.wrapping_sub(previous));
        previous = tick;
        if let Some((length, crc)) = image.advance() {
            state.set_running_image(length, crc);
        }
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
        let demand = inputs.drive_hz(&mut state, now, high(BOARD.fg));
        let chirp = state.sample_keys(now, BOARD.keys.map(|pin| !high(pin)));
        if latched != state.motor_latched() {
            latched = state.motor_latched();
            boot::save_motor_latch(latched);
        }
        if demand != hz {
            hz = demand;
            waveform(BOARD.fan_clock, hz);
        }
        if state.take_identify_chirp() || chirp {
            waveform(BOARD.buzzer, KEY_CHIRP_HZ);
            chirp_end = Some(now + u64::from(KEY_CHIRP_MS));
        } else if chirp_end.is_some_and(|end| now >= end) {
            waveform(BOARD.buzzer, 0);
            chirp_end = None;
        }
        if let Some(sensor) = sensor.as_mut() {
            sensor.step(now, &mut state);
        }
        if settings.step(now, &mut state) {
            // Restored state is the baseline, not a series of user changes.
            reports = Reports::new(&state);
        }
        if now >= refresh {
            panel.refresh(state.display());
            refresh = now + 50;
        }
        panel.step(BOARD.panel);
        radio::service(
            &mut radio_uart,
            &mut link,
            &mut reports,
            now,
            &mut state,
            &mut inputs,
        );
        boot::feed();
    }
}
pub(super) fn stop() -> ! {
    waveform(BOARD.fan_clock, 0);
    loop {
        core::hint::spin_loop()
    }
}
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    stop()
}
