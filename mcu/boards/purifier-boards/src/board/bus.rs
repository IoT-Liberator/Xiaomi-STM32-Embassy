//! The I2C buses. The HAL sets clock and pins up, [`drv_i2c_v1`] does the transfers.
use embassy_embedded_hal::adapter::BlockingAsync;
use embassy_stm32::{
    i2c::{I2c, Master},
    mode::Blocking,
    pac::{gpio::Gpio, i2c::I2c as Regs},
};

/// One physical bus. Each transfer blocks for 5 ms at most.
pub type Bus = BlockingAsync<drv_i2c_v1::Master<Wires>>;

const LIMIT_US: u64 = 5000;

#[cfg(feature = "meb1")]
fn by_hand(port: Gpio, pin: usize, on: bool) {
    use embassy_stm32::pac::gpio::vals::Moder;
    let mode = if on { Moder::OUTPUT } else { Moder::ALTERNATE };
    port.moder().modify(|w| w.set_moder(pin, mode));
}

/// Open drain all the time, driven by the port or by the controller.
#[cfg(not(feature = "meb1"))]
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
pub(super) fn pin(
    p: &mut embassy_stm32::Peri<'static, impl embassy_stm32::gpio::Pin>,
) -> (Gpio, usize) {
    (
        p.reborrow().into::<embassy_stm32::gpio::AnyPin>().block(),
        p.pin() as usize,
    )
}

/// Take over a bus with its final clock.
pub(super) fn new(
    set_up: I2c<'static, Blocking, Master>,
    regs: Regs,
    scl: (Gpio, usize),
    sda: (Gpio, usize),
) -> Bus {
    let wires = Wires {
        regs,
        scl,
        sda,
        _set_up: set_up,
    };
    Bus::new(drv_i2c_v1::Master::new(wires, LIMIT_US))
}
