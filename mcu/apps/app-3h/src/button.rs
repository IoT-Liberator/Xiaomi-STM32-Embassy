//! Polled back button: debounced edges to the panel gestures (`crate::oled::key`), presses to
//! the log.
use embassy_stm32::gpio::Input;
use embassy_time::{Duration, Timer};
use panel_service::KeyInput;
use purifier_core::button::Press;

#[embassy_executor::task]
pub async fn button_task(pin: Input<'static>) {
    let mut button = KeyInput::new(ui_3h::input::Key::Back, board_3h::BUTTON);
    loop {
        board_3h::boot_attempt::note_step(board_3h::boot_attempt::step::KEYS);
        let now_ms = embassy_time::Instant::now().as_millis();
        let pressed = pin.is_low() == board_3h::BUTTON_ACTIVE_LOW;
        let (edge, press) = button.sample(now_ms, pressed);
        if let Some(edge) = edge {
            crate::oled::key(edge);
        }
        match press {
            Some(Press::Short) => defmt::info!("button: short"),
            Some(Press::Long) => defmt::info!("button: long"),
            None => {}
        }
        Timer::after(Duration::from_millis(board_3h::BUTTON_POLL_MS)).await;
    }
}
