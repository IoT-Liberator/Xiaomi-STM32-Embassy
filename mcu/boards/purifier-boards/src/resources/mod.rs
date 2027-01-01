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
    /// EEPROM and tag reader, also climate on boards with one shared bus.
    pub(crate) storage: Option<Bus>,
    #[cfg(any(feature = "wiring-meb1", feature = "wiring-za1"))]
    pub(crate) climate: Option<Bus>,
    pub(crate) keys: Option<KeyInputs>,
    /// The control pass starts and stops notes. The timer plays them.
    pub speaker: Speaker,

    pub(crate) light: lights::Light,
    pub(crate) _reserved: crate::board::wiring::Reserved,

    /// PC10 (possible second sensor line) and PB9 (function unknown).
    /// Both stay high for the lifetime of the firmware.
    #[cfg(feature = "wiring-ac-m6-b01")]
    pub(crate) _idle_high: [core::mem::ManuallyDrop<Output<'static>>; 2],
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

    /// Transfer the bus of the EEPROM and the tag reader once. On 3H, 4 and 4 Pro the climate
    /// sensor is on it too.
    pub fn take_storage(&mut self) -> Bus {
        self.storage.take().expect("storage bus already claimed")
    }

    /// Return the independent bus when present. Otherwise the climate
    /// task shares storage. The touch or gas controller can share climate.
    pub fn take_climate(&mut self) -> Option<Bus> {
        #[cfg(any(feature = "wiring-meb1", feature = "wiring-za1"))]
        return Some(self.climate.take().expect("climate bus already claimed"));
        #[cfg(not(any(feature = "wiring-meb1", feature = "wiring-za1")))]
        None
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
