//! Polled back button: debounced edges to the panel gestures (`crate::ui::display::key`), presses to
//! the log.
use embassy_stm32::gpio::Input;
use embassy_time::{Duration, Timer};
use purifier_core::button::Press;
use purifier_ui::panel::KeyInput;

#[embassy_executor::task]
pub async fn button_task(pin: Input<'static>) {
    let mut button = KeyInput::new(purifier_ui::keys::Key::Back, purifier_boards::BUTTON);
    loop {
        purifier_boards::boot_attempt::note_step(purifier_boards::boot_attempt::step::KEYS);
        let now_ms = embassy_time::Instant::now().as_millis();
        let pressed = pin.is_low() == purifier_boards::BUTTON_ACTIVE_LOW;
        let (edge, press) = button.sample(now_ms, pressed);
        if let Some(edge) = edge {
            crate::ui::display::key(edge);
        }
        match press {
            Some(Press::Short) => defmt::info!("button: short"),
            Some(Press::Long) => defmt::info!("button: long"),
            None => {}
        }
        Timer::after(Duration::from_millis(purifier_boards::BUTTON_POLL_MS)).await;
    }
}
