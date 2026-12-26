//! Independent handles handed to the 3H tasks in apps/purifier/src/runtime/mb3.rs.
use crate::{
    DoorInput, Oled, TouchInput,
    drivers::{buzzer, fan, i2c, io::Serial, lights},
};
use embassy_stm32::gpio::{Input, Output};
/// Output lines that the stock firmware sets up at start-up. They are claimed and held at the
/// stock start-up level so that the attached parts see what they expect
/// (`docs/PINMAP_AC-M6-B01.md`). The PM task and the tag reader take over theirs, the others
/// keep that level.
pub struct IdleLines {
    /// PA15, control line of the particle sensor, high. A low pulse of 1 s returns the
    /// header-0x43 sensor to its frame stream. Moved to the PM task.
    pub pm_ctl_a: Output<'static>,
    /// PC10, second control line of the particle sensor (inferred), high.
    pub pm_ctl_b: Output<'static>,
    /// PB8, RFID reader reset: high at start, then held low by the tag reader (`rfid.rs`).
    pub rfid_reset: Output<'static>,
    /// PB9, high. What it drives is unknown.
    pub pb9: Output<'static>,
}
/// OLED panel lines.
pub struct OledBus {
    /// SPI2 PB13/PB15, DMA1 stream 4. PB12 selects the display and PB14 selects data.
    pub panel: Oled,
    /// PC6, reset, low (held in reset) until the display task releases it.
    pub reset: Output<'static>,
}
/// Initialized board peripherals.
pub struct Board {
    /// Dedicated supervisor cadence.
    pub sup_tick: crate::sup_tick::SupTick,
    /// Interrupt-driven host link on USART1 PA9/PA10.
    pub link_uart: Serial,
    /// Particle sensor UART: PA12 RX and PA11 TX.
    /// TX carries the identity requests to a header-0x43 sensor (`purifier/src/mb3/pm.rs`).
    pub pm_uart: Serial,
    /// I2C1 on PB6/PB7: AF4 open-drain with pull-ups, 100 kHz.
    /// The bus also carries the settings EEPROM at 0x50 and the filter tag reader.
    /// Blocking mode avoids DMA, which the pinned simulator does not model. Transfers use no
    /// interrupt; `init` masks the two I2C1 lines again after the HAL enabled them.
    pub th_i2c: i2c::Bus,
    /// I2C3 for the touch controller: SCL PA8, SDA PC9, AF4 with pull-ups, 100 kHz, blocking
    /// with a bus timeout (an absent controller ends each transfer in an error, never a hang).
    pub touch_i2c: i2c::Bus,
    /// Touch controller interrupt on PC7, rising edge, no internal pull.
    pub touch_irq: TouchInput,
    /// Lines held at their stock start-up level.
    pub idle: IdleLines,
    /// OLED panel.
    pub oled: OledBus,
    /// Fan clock on PA1.
    pub fan_clock: fan::FanClock,
    /// TIM8 channel 3 buzzer.
    pub buzzer: buzzer::Buzzer,
    /// Door input on PB4, high means open.
    pub door: DoorInput,
    /// Polled button input on PC12, with no internal pull.
    pub button: Input<'static>,
    /// The three air-quality LEDs (PA6, PA7, PB0).
    pub aqi_leds: lights::AqiLeds,
}
