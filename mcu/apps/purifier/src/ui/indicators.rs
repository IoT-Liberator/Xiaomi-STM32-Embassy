//! The three air-quality LEDs. Stock: the PM2.5 band of the latest reading (limits 35, the
//! EEPROM "good" threshold, 115, 150, 250) lights LED 0 for bands 0-1, 1 for 2-3 and 2 for 4-5,
//! at 10 % duty when the display is bright and 3 % when dim; nothing while the purifier is off,
//! the display is off or there is no reading (`purifier_core::indicator`). With the curve
//! active the LED follows the curve's three bands of the one-minute mean (`docs/AUTO_CURVE.md`).
use purifier_ui::panel::IndicatorRequests;

static LEDS: IndicatorRequests = IndicatorRequests::new();

/// Select a channel and duty cycle for the board.
pub fn show(led: Option<u8>, duty_pct: u8) {
    LEDS.show(led, duty_pct);
}

#[embassy_executor::task]
pub async fn aqi_led_task(mut leds: purifier_boards::aqi_led::AqiLeds) {
    LEDS.drive(|led, duty| leds.show(led, duty)).await
}
