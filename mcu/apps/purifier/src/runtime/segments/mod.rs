//! Polled Cortex-M0 runtime. The application starts at the same reset
//! vector in the packed transfer and on CortexSim. See segments.x for the
//! loader boundary, boot.rs for exception routing and independent cutoff.
//! Appliance owns settings and demand. Radio and display send at most one
//! byte per pass so the next contact and feedback samples never wait on TX.
//! Hardware access belongs here. `../../polling/mod.rs` holds the control
//! history between passes. `../../miio/mod.rs` receives the host bytes.
mod boot;
mod climate;
mod display;
mod radio;
mod registers;
mod settings;

use crate::stm32f030::uart::Uart;
use miot_session::Reports;
use purifier::{Appliance, Polling};
use purifier_profiles::Target;

const BOARD: purifier_boards::BoardProfile = match Target::selected(env!("PRODUCT")) {
    Some(target @ Target::Polled(_)) => purifier_boards::BoardProfile::bind(target.product()),
    _ => panic!("register adapter requires a segment board with numeric bindings"),
};
use purifier_profiles::tone::{KEY_CHIRP_HZ, KEY_CHIRP_MS};
use registers::{high, ticks, waveform};

#[inline(never)]
fn run() -> ! {
    registers::clocks(BOARD.clocks);
    boot::route_vectors();
    let (mut latched, reset_cause) = boot::restore_motor_latch();
    registers::timer();
    waveform(BOARD.pins.fan_clock, 0);
    waveform(BOARD.pins.buzzer, 0);
    let mut chirp_end = None;
    for key in BOARD.pins.keys {
        registers::input(key, true);
    }
    registers::input(BOARD.pins.door, true);
    registers::input(BOARD.pins.fg, false);
    if let Some(pin) = BOARD.pins.particle_enable {
        registers::output(pin, true);
    }
    if let Some(pin) = BOARD.pins.held_low {
        registers::output(pin, false);
    }
    let mut radio_uart = radio::buffered(Uart::start(
        BOARD.pins.radio_uart,
        const { stm32f0_wiring::uart_timing(BOARD.clocks, BOARD.pins.radio_uart) },
    ));
    let particle_uart = Uart::start(
        BOARD.pins.pms_uart,
        const { stm32f0_wiring::uart_timing(BOARD.clocks, BOARD.pins.pms_uart) },
    );
    let mut state = Appliance::with_segments(&BOARD);
    state.set_reset_cause(reset_cause);
    if latched {
        state.restore_motor_latch();
    }
    let mut sensor = climate::Sensor::new();
    let mut panel = display::Transfer::default();
    let mut settings = settings::Memory::new();
    let mut refresh = 0;
    let mut link = state.radio_link();
    let mut reports = Reports::new(&state);
    let mut now = 0u64;
    let mut previous = ticks();
    let mut inputs = Polling::new(high(BOARD.pins.fg));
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
        let (demand, chirp) = purifier_runtime::pass::run(&mut PolledPass {
            now,
            state: &mut state,
            inputs: &mut inputs,
            radio: &mut radio_uart,
            reports: &mut reports,
            link: &mut link,
            settings: &mut settings,
            particles: &particle_uart,
            climate: sensor.as_mut(),
            chirp: false,
        });
        if latched != state.motor_latched() {
            latched = state.motor_latched();
            boot::save_motor_latch(latched);
        }
        if demand != hz {
            hz = demand;
            waveform(BOARD.pins.fan_clock, hz);
        }
        if state.take_identify_chirp() || chirp {
            waveform(BOARD.pins.buzzer, KEY_CHIRP_HZ);
            chirp_end = Some(now + u64::from(KEY_CHIRP_MS));
        } else if chirp_end.is_some_and(|end| now >= end) {
            waveform(BOARD.pins.buzzer, 0);
            chirp_end = None;
        }
        if let Some(bus) = BOARD.display_bus() {
            if now >= refresh {
                if let Some(frame) = state.display() {
                    panel.refresh(frame);
                }
                refresh = now + display::REFRESH_TICKS;
            }
            panel.step(bus);
        }
        boot::feed();
    }
}

/// Complete one nonblocking visit to each peripheral. Large state stays
/// borrowed so a radio transaction cannot copy the filter or motor history.
struct PolledPass<'a> {
    now: u64,
    state: &'a mut Appliance<purifier::Numeric>,
    inputs: &'a mut Polling,
    radio: &'a mut crate::stm32f030::uart::dma::Buffered,
    reports: &'a mut Reports<Appliance<purifier::Numeric>>,
    link: &'a mut miot_session::Link,
    settings: &'a mut settings::Memory,
    particles: &'a Uart,
    climate: Option<&'a mut climate::Sensor>,
    chirp: bool,
}

impl purifier_runtime::pass::Adapter for PolledPass<'_> {
    type Output = (u16, bool);

    fn restore(&mut self) {
        self.settings.step(self.now, self.state, self.reports);
    }

    fn contacts(&mut self) -> u8 {
        u8::from(high(BOARD.pins.door))
    }

    fn host(&mut self, open: u8) {
        self.state.contact(open != 0);
        radio::service(
            self.radio,
            self.link,
            self.reports,
            self.now,
            self.state,
            self.inputs,
        );
    }

    fn sensors(&mut self) {
        self.inputs.particle_tx(
            self.now,
            |byte| self.particles.try_send(byte),
            || self.particles.transmit_complete(),
        );
        let byte = self.particles.receive_checked().unwrap_or_else(|_| {
            self.inputs.particle_error();
            None
        });
        self.inputs.sample_particles(self.state, self.now, byte);
        if let Some(sensor) = self.climate.as_mut() {
            sensor.step(self.now, self.state);
        }
    }

    fn operator(&mut self, open: u8) {
        self.state.contact(open != 0);
        self.chirp = self
            .state
            .sample_keys(self.now, BOARD.pins.keys.map(|pin| !high(pin)));
    }

    fn apply(&mut self, _: u8) -> Self::Output {
        (
            self.inputs.drive_hz(
                self.state,
                self.now,
                high(BOARD.pins.fg),
                self.settings.startup_resolved(),
            ),
            self.chirp,
        )
    }
}

pub(super) fn stop() -> ! {
    waveform(BOARD.pins.fan_clock, 0);
    loop {
        core::hint::spin_loop()
    }
}
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    stop()
}
