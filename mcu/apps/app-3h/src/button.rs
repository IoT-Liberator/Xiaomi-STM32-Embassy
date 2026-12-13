//! Polled back button: debounced edges to the panel gestures (`crate::oled::key`) and qualified
//! presses to the host link (`Event::Button`).
use embassy_stm32::gpio::Input;
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, channel::Channel};
use embassy_time::{Duration, Timer};
use purifier_core::button::{Button, Press};

/// Discrete presses of the rear button and the touch key: detection time in milliseconds since
/// boot, key identifier on the host link (`BUTTON_ID` or `TOUCH_ID`) and the press.
pub static BUTTON_PRESSES: Channel<CriticalSectionRawMutex, (u64, u8, Press), 4> = Channel::new();

#[embassy_executor::task]
pub async fn button_task(pin: Input<'static>) {
    let mut button = Button::new(board_3h::BUTTON);
    let mut dropped = 0u32;
    loop {
        let now_ms = embassy_time::Instant::now().as_millis();
        let pressed = pin.is_low() == board_3h::BUTTON_ACTIVE_LOW;
        let before = button.level();
        let press = button.sample(purifier_core::Instant::from_millis(now_ms), pressed);
        if let (Some(was), Some(now)) = (before, button.level())
            && was != now
        {
            crate::oled::key(ui_3h::input::Key::Back, now, now_ms);
        }
        if let Some(press) = press {
            match press {
                Press::Short => defmt::info!("button: short"),
                Press::Long => defmt::info!("button: long"),
            }
            if BUTTON_PRESSES
                .try_send((now_ms, board_3h::BUTTON_ID, press))
                .is_err()
            {
                dropped = dropped.saturating_add(1);
                if dropped.is_power_of_two() {
                    defmt::warn!("button presses dropped: {}", dropped);
                }
            }
        }
        Timer::after(Duration::from_millis(board_3h::BUTTON_POLL_MS)).await;
    }
}
