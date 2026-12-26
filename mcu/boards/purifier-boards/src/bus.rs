//! The two I2C buses. The HAL sets clock and pins up, [`drv_i2c_v1`] does the transfers.
use embassy_stm32::{
    i2c::{I2c, Master},
    mode::Blocking,
    pac::{
        gpio::{Gpio, vals::Moder},
        i2c::I2c as Regs,
    },
};

/// One bus, blocking.
pub type Bus = drv_i2c_v1::Master<Wires>;

fn by_hand(port: Gpio, pin: usize, on: bool) {
    let mode = if on { Moder::OUTPUT } else { Moder::ALTERNATE };
    port.moder().modify(|w| w.set_moder(pin, mode));
}

drv_i2c_v1::wires!(by_hand);

pub(crate) fn new(
    set_up: I2c<'static, Blocking, Master>,
    regs: Regs,
    scl: (Gpio, usize),
    sda: (Gpio, usize),
    limit_ms: u32,
) -> Bus {
    let wires = Wires {
        regs,
        scl,
        sda,
        _set_up: set_up,
    };
    Bus::new(wires, u64::from(limit_ms) * 1000)
}
