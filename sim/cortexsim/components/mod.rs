//! Models that describe appliance-specific behavior. Generic components
//! and instruments come from the simulator.
pub mod chime;
pub mod fan;
pub mod touch;
pub mod touch_keys;
pub use chime::Chime;
pub use cortexsim_purifier::devices::{
    clrc663, ee24, led_digits, pms, pwm_out, sgp30, sht3x, sht4x, ssd1320, ssd1327, switch,
    uart_feed, Clrc663, Device, Ee24, Io, LedDigits, Ntag, Password, Pms, PwmOut, Sgp30, Sht3x,
    Sht4x, Ssd1320, Ssd1327, UartFeed,
};
pub use touch::Touch;
pub use touch_keys::TouchKeys;
