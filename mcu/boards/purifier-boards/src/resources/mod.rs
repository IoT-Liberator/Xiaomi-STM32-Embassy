//! One set of ports returned by init.rs on every board. The motor, panel
//! and particle receiver each have one owner. Remaining ports can move to
//! tasks or stay with the control loop (borrowed operations in control.rs).
pub mod keys;
pub use crate::board::wiring::KeyInputs;
mod motor;
pub use motor::Motor;
mod control;
pub use control::Speaker;

use crate::drivers::{Oled, i2c, io::Serial, lights};
use embassy_stm32::{
    gpio::Output,
    usart::{BufferedUartRx, BufferedUartTx},
};
use purifier_profiles::boards::BUFFERED_I2C_CAPACITY;

/// An I2C bus. Each transfer blocks for 5 ms at most. The application shares it between tasks.
pub type Bus = i2c::Bus;

/// Physical interfaces claimed at startup. Clock and pin selection stay in the board crate.
pub struct Ports {
    pub(crate) motor: Option<Motor>,
    pub(crate) oled: Option<Oled>,
    /// Reader reset polarity depends on the controller.
    pub(crate) rfid_rst: Option<Output<'static>>,
    /// Buffered link to the host.
    pub(crate) miio: Option<Serial>,
    pub(crate) pm_rx: Option<BufferedUartRx<'static>>,
    /// Keep TX driven even while the particle sensor only streams data.
    pub(crate) pm_tx: Option<BufferedUartTx<'static>>,
    /// Sensor supply or SET line.
    pub(crate) sensor: Output<'static>,
    pub(crate) i2c: [Option<i2c::RoutedBus>; BUFFERED_I2C_CAPACITY],
    pub(crate) keys: Option<KeyInputs>,
    /// The control pass starts and stops notes. The timer plays them.
    pub speaker: Speaker,

    pub(crate) light: lights::Light,
    pub(crate) _reserved: crate::board::wiring::Reserved,

    // Keep unowned levels stable when the other ports move into tasks.
    #[cfg(wired = "sensor_aux")]
    pub(crate) _sensor_aux: core::mem::ManuallyDrop<Output<'static>>,
    #[cfg(wired = "idle_high")]
    pub(crate) _idle_high: core::mem::ManuallyDrop<Output<'static>>,
}

impl Ports {
    /// One buffered UART goes to the control task on every board.
    pub fn take_host(&mut self) -> Serial {
        self.miio.take().expect("host UART already claimed")
    }

    /// Move ownership of reset to the RFID task.
    pub fn take_reader_reset(&mut self) -> Option<Output<'static>> {
        self.rfid_rst.take()
    }

    /// Move the panel inputs to the sampler.
    pub fn take_keys(&mut self) -> KeyInputs {
        self.keys.take().expect("key inputs already claimed")
    }

    /// Transfer the motor, its interlocks and its deadline to the executor once.
    pub fn take_motor(&mut self) -> Motor {
        self.motor.take().expect("motor already claimed")
    }

    /// Transfer the SPI bus and display control lines to the display task once.
    pub fn take_oled(&mut self) -> Option<Oled> {
        self.oled.take()
    }

    /// Transfer each physical I2C controller once, identified by its instance.
    pub fn take_i2c(&mut self) -> [Option<i2c::RoutedBus>; BUFFERED_I2C_CAPACITY] {
        core::mem::take(&mut self.i2c)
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
