//! The independent rear button supplies the regular clock for held
//! gestures while the touch interrupt is quiet.
use embassy_stm32::gpio::Input;
use embassy_time::{Duration, Timer};
use purifier_core::button::Press;
use purifier_ui::panel::KeyInput;

#[embassy_executor::task]
pub(super) async fn button_task(pin: Input<'static>) {
    let mut button = KeyInput::new(purifier_ui::keys::Key::Back, purifier_boards::keys::BUTTON);
    loop {
        purifier_boards::retained_state::note_step(purifier_core::boot::step::KEYS);
        let now_ms = embassy_time::Instant::now().as_millis();
        let pressed = pin.is_low() == purifier_boards::keys::BUTTON_ACTIVE_LOW;
        let (edge, press) = button.sample(now_ms, pressed);
        if let Some(edge) = edge {
            super::edge(edge).await;
        } else {
            super::INPUTS
                .send((now_ms, super::Sample::Key(purifier_ui::panel::Input::Tick)))
                .await;
        }
        // Press classifies the sample for logging. The panel chooses the action.
        match press {
            Some(Press::Short) => defmt::info!("button: short"),
            Some(Press::Long) => defmt::info!("button: long"),
            None => {}
        }
        Timer::after(Duration::from_millis(purifier_boards::keys::BUTTON_POLL_MS)).await;
    }
}
