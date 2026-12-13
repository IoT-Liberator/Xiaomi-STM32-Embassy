//! The three air-quality LEDs. Stock: the PM2.5 band of the latest reading (limits 35, the
//! EEPROM "good" threshold, 115, 150, 250) lights LED 0 for bands 0-1, 1 for 2-3 and 2 for 4-5,
//! at 10 % duty when the display is bright and 3 % when dim; nothing while the purifier is off,
//! the display is off or there is no reading (`purifier_core::indicator`). With the curve
//! active the LED follows the curve's three bands of the one-minute mean (spec §3.7).
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, signal::Signal};

/// LED and duty in percent; `None` for all off.
static WANT: Signal<CriticalSectionRawMutex, (Option<u8>, u8)> = Signal::new();

/// Ask for `led` at `duty_pct`. Cheap: the task writes the timers only on a change.
pub fn show(led: Option<u8>, duty_pct: u8) {
    WANT.signal((led, duty_pct));
}

/// Owns the LED timers.
#[embassy_executor::task]
pub async fn aqi_led_task(mut leds: board_3h::aqi_led::AqiLeds) {
    loop {
        let (led, duty) = WANT.wait().await;
        leds.show(led, duty);
    }
}
