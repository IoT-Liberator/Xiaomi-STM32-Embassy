//! One set of ports returned by init.rs on every board. The motor, panel
//! and particle receiver each have one owner. Remaining ports can move to
//! tasks or stay with the control loop (borrowed operations in control.rs).
mod motor;
pub use motor::Motor;
#[cfg(feature = "polled-io")]
mod control;

use crate::drivers::{Oled, i2c, io::Serial, lights};
use embassy_stm32::{
    gpio::{Input, Output},
    usart::{BufferedUartRx, BufferedUartTx},
};

/// An I2C bus. Each transfer blocks for 5 ms at most. The application shares it between tasks.
pub type Bus = i2c::Bus;

/// A peripheral whose owner depends on the scheduling policy. Polling code
/// borrows through Ports methods so it cannot bypass framing or reset rules.
pub struct Port<T> {
    pub(crate) handle: T,
}

#[cfg(feature = "mb3")]
impl<T> Port<T> {
    /// Move the handle to its dedicated Embassy task during startup.
    pub fn into_task(self) -> T {
        self.handle
    }
}

/// Physical interfaces claimed at startup. Clock and pin selection stay in the board crate.
pub struct Ports {
    pub(crate) motor: Option<Motor>,
    pub(crate) oled: Option<Oled>,
    /// Active-low panel reset.
    pub oled_rst: Port<Output<'static>>,
    /// Reader reset polarity depends on the controller.
    pub(crate) rfid_rst: Option<Output<'static>>,
    /// Buffered link to the host.
    pub(crate) miio: Option<Serial>,
    pub(crate) pm_rx: Option<BufferedUartRx<'static>>,
    /// Keep TX driven even while the particle sensor only streams data.
    pub(crate) pm_tx: Option<BufferedUartTx<'static>>,
    /// Sensor supply or SET line.
    pub sensor: Port<Output<'static>>,
    /// EEPROM and tag reader, also climate on boards with one shared bus.
    pub(crate) storage: Option<Bus>,
    #[cfg(any(feature = "meb1", feature = "za1"))]
    pub(crate) climate: Option<Bus>,
    #[cfg(feature = "polled-io")]
    pub(crate) keys: Option<KeyInputs>,
    #[cfg(feature = "vb4")]
    pub(crate) buzzer_enable: Output<'static>,
    #[cfg(feature = "mb3")]
    /// Rising edge from the touch controller.
    pub touch_irq: crate::drivers::contacts::TouchInput,

    #[cfg(feature = "polled-io")]
    pub(crate) light: lights::Light,
    #[cfg(feature = "polled-io")]
    pub(crate) _reserved: crate::board::idle::Reserved,

    /// Dedicated touch controller bus.
    #[cfg(feature = "mb3")]
    pub touch_i2c: i2c::Bus,
    #[cfg(feature = "mb3")]
    /// Fixed-pitch buzzer controlled by the tone task.
    pub buzzer: crate::drivers::buzzer::Buzzer,
    #[cfg(feature = "mb3")]
    /// Air quality indicators beside the display.
    pub aqi_leds: lights::AqiLeds,
    #[cfg(feature = "mb3")]
    /// Rear panel button sampled independently of touch events.
    pub button: Input<'static>,
    /// PC10 (possible second sensor line) and PB9 (function unknown).
    /// Both stay high for the lifetime of the firmware.
    #[cfg(feature = "mb3")]
    pub(crate) _idle_high: [core::mem::ManuallyDrop<Output<'static>>; 2],
}

/// GPIO buttons or a touch interrupt, with the optional gesture receiver.
#[cfg(feature = "polled-io")]
pub struct KeyInputs {
    pub(crate) key: crate::drivers::contacts::Line,
    pub(crate) other_keys: [Option<Input<'static>>; 2],
    #[cfg(feature = "za1")]
    pub(crate) gestures: Serial,
}

impl Ports {
    /// One buffered UART goes to the control task on every board.
    pub fn take_host(&mut self) -> Serial {
        self.miio.take().expect("host UART already claimed")
    }

    /// Move ownership of reset to the RFID task.
    pub fn take_reader_reset(&mut self) -> Output<'static> {
        self.rfid_rst.take().expect("reader reset already claimed")
    }

    /// Move the panel inputs to the sampler.
    #[cfg(feature = "polled-io")]
    pub fn take_keys(&mut self) -> KeyInputs {
        self.keys.take().expect("key inputs already claimed")
    }

    /// Transfer the motor, its interlocks and its deadline to the executor once.
    pub fn take_motor(&mut self) -> Motor {
        self.motor.take().expect("motor already claimed")
    }

    /// Transfer the SPI bus and display control lines to the display task once.
    pub fn take_oled(&mut self) -> Oled {
        self.oled.take().expect("display already claimed")
    }

    /// Transfer the bus of the EEPROM and the tag reader once. On 3H, 4 and 4 Pro the climate
    /// sensor is on it too.
    pub fn take_storage(&mut self) -> Bus {
        self.storage.take().expect("storage bus already claimed")
    }

    /// Transfer the bus of the climate sensor once. On Elite the touch keys are on it, on
    /// Smartmi the gas sensor.
    #[cfg(any(feature = "meb1", feature = "za1"))]
    pub fn take_climate(&mut self) -> Bus {
        self.climate.take().expect("climate bus already claimed")
    }

    /// Hand the particle transmitter to the same task as the receiver.
    pub fn take_particle_tx(&mut self) -> BufferedUartTx<'static> {
        self.pm_tx
            .take()
            .expect("particle transmitter already claimed")
    }

    /// Hand the sensor RX ring to its receiver task.
    pub fn take_particle_rx(&mut self) -> BufferedUartRx<'static> {
        self.pm_rx
            .take()
            .expect("particle receiver already claimed")
    }
}
