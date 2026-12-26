//! I2C transport for all boards. The 3H tasks use the blocking master
//! directly. Ports adapts it to the async API used by its sensor tasks.
//! GPIO recovery uses the F4 mode register or the F1/GD32 pin configuration.
use embassy_stm32::{
    i2c::{I2c, Master},
    mode::Blocking,
    pac::{gpio::Gpio, i2c::I2c as Regs},
};

/// The blocking I2C master, retaining the HAL peripheral for its lifetime.
pub type Bus = drv_i2c_v1::Master<Wires>;

#[cfg(any(feature = "mb3", feature = "meb1"))]
fn by_hand(port: Gpio, pin: usize, on: bool) {
    use embassy_stm32::pac::gpio::vals::Moder;
    let mode = if on { Moder::OUTPUT } else { Moder::ALTERNATE };
    port.moder().modify(|w| w.set_moder(pin, mode));
}

/// Open drain all the time, driven by the port or by the controller.
#[cfg(not(any(feature = "mb3", feature = "meb1")))]
fn by_hand(port: Gpio, pin: usize, on: bool) {
    use embassy_stm32::pac::gpio::vals::CnfOut;
    let cnf = if on {
        CnfOut::OPEN_DRAIN
    } else {
        CnfOut::ALT_OPEN_DRAIN
    };
    port.cr(pin / 8).modify(|w| w.set_cnf_out(pin % 8, cnf));
}

drv_i2c_v1::wires!(by_hand);

/// GPIO identity for recovery, taken before the HAL consumes the pin.
pub(crate) fn pin(
    p: &mut embassy_stm32::Peri<'static, impl embassy_stm32::gpio::Pin>,
) -> (Gpio, usize) {
    (
        p.reborrow().into::<embassy_stm32::gpio::AnyPin>().block(),
        p.pin() as usize,
    )
}

/// Take over a bus with its final clock.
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
