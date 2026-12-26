//! 3H startup. Spawn the board tasks before enabling interrupts. The link
//! task in `mb3/control.rs` runs the control cycle and publishes the demand.
use crate::{
    health,
    mb3::{self, RESET_CAUSE, aqi_led, beep, button, control, filter, i2c1, oled, pm, touch},
};
use core::sync::atomic::Ordering;
use embassy_executor::Spawner;
use embassy_time::{Duration, Timer};

#[embassy_executor::task]
async fn heartbeat() {
    let mut n = 0u32;
    loop {
        Timer::after(Duration::from_millis(500)).await;
        n = n.wrapping_add(1);
        defmt::info!("heartbeat {}", n);
    }
}

pub(crate) fn start(spawner: Spawner) {
    // SAFETY: first statement of `main`: RAM is initialised, no driver exists and interrupts
    // are still masked (see `mb3/startup.rs`). They stay masked until the end of this function.
    unsafe { purifier_boards::handoff::select_runtime_vectors() };
    // A probe attach must not trip the supervisor deadline.
    purifier_boards::debug_halt::freeze_supervisor_timers_on_halt();
    RESET_CAUSE.store(purifier_boards::take_reset_cause(), Ordering::Relaxed);
    let mut board = purifier_boards::init();
    let motor = board.take_motor();
    purifier_boards::watchdog::feed();
    let nv_image = cortex_m::singleton!(: [u8; eeprom_3h::SIZE] = [0xFF; eeprom_3h::SIZE])
        .expect("EEPROM image buffer taken once");
    defmt::info!(
        "purifier hello: v{} miio ext {}",
        env!("CARGO_PKG_VERSION"),
        link_service::EXTENSION_VERSION
    );
    spawner.spawn(health::healthy_task().expect("spawn healthy task"));
    // Lines without a driver keep their start-up level for the life of the firmware; dropping
    // them would float the pins.
    let purifier_boards::IdleLines {
        pm_ctl_a: pm_set,
        pm_ctl_b,
        rfid_reset,
        pb9,
    } = board.idle;
    core::mem::forget((pm_ctl_b, pb9));
    spawner.spawn(heartbeat().expect("spawn heartbeat task"));
    spawner.spawn(control::control_link_task(board.link_uart).expect("spawn control link task"));
    spawner.spawn(pm::pm_task(board.pm_uart, pm_set).expect("spawn PM task"));
    spawner.spawn(beep::beep_task(board.buzzer).expect("spawn beep task"));
    spawner.spawn(aqi_led::aqi_led_task(board.aqi_leds).expect("spawn AQI LED task"));
    spawner.spawn(oled::oled_task(board.oled).expect("spawn OLED task"));
    spawner.spawn(button::button_task(board.button).expect("spawn button task"));
    spawner.spawn(touch::touch_task(board.touch_i2c, board.touch_irq).expect("spawn touch task"));
    spawner.spawn(filter::filter_task().expect("spawn filter task"));
    spawner.spawn(i2c1::i2c1_task(board.th_i2c, nv_image, rfid_reset).expect("spawn I2C1 task"));
    mb3::start_motor(motor);
    // SAFETY: every driver exists and every interrupt line has its level; no critical section
    // is active. Nothing has run with interrupts unmasked since the bootloader's hand-off.
    unsafe { purifier_boards::critical::unmask() };
}
