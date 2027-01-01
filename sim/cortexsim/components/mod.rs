//! Models that describe appliance-specific behavior. Generic components
//! and instruments come from the simulator.
pub mod chime;
pub mod fan;
pub mod touch;
pub mod touch_keys;
pub use chime::Chime;
pub use cortexsim_devices::{
    clrc663, ee24, led_digits, ntag213, pms, pwm_out, sgp30, sht3x, sht4x, ssd1320, ssd1327,
    switch, uart_peer, Clrc663, CubicAnswers, Device, Ee24, Io, LedDigits, Ntag, NtagConfig,
    Password, Pms, PmsConfig, PwmOut, RawSignals, Sgp30, Sht3x, Sht4x, Ssd1320, Ssd1327, UartPeer,
};
pub use touch::Touch;
pub use touch_keys::TouchKeys;

/// Filter tag protection and PACK used by the appliance fixtures.
pub fn filter_tag(uid: [u8; 7], password: Password) -> Ntag {
    Ntag::new(
        uid,
        password,
        NtagConfig {
            auth0: 4,
            access: 0x80,
            pack: [0x80, 0x80],
        },
    )
}

/// Repeating gas signals of the original purifier fixture.
pub fn gas_sensor() -> Sgp30 {
    let mut sensor = Sgp30::new();
    sensor.eco2_ppm = 400;
    sensor.tvoc_ppb = 0;
    sensor.raw = (0..12)
        .map(|i| RawSignals {
            hydrogen: 12345,
            ethanol: 19500 - 100 * i,
        })
        .collect();
    sensor
}
