//! I2C transport for all boards. The shared async adapter in
//! purifier-sensors/src/bus.rs releases the blocking master between transfers.
//! GPIO recovery uses the F4 mode register or the F1/GD32 pin configuration.
//! See `crates/drivers/i2c-v1/src/master/recovery.rs` for the bus sequence.
use embassy_stm32::{
    i2c::{I2c, Master},
    mode::Blocking,
    pac::{gpio::Gpio, i2c::I2c as Regs},
};

/// The blocking I2C master, retaining the HAL peripheral for its lifetime.
pub type Bus = drv_i2c_v1::Master<Wires>;

/// A physical controller and its exclusively owned bus.
pub type RoutedBus = (u8, Bus);

#[cfg(stm32f4)]
fn by_hand(port: Gpio, pin: usize, on: bool) {
    use embassy_stm32::pac::gpio::vals::Moder;
    let mode = if on { Moder::OUTPUT } else { Moder::ALTERNATE };
    port.moder().modify(|w| w.set_moder(pin, mode));
}

/// Open drain all the time, driven by the port or by the controller.
#[cfg(not(stm32f4))]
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

pub(crate) fn configured(
    set_up: I2c<'static, Blocking, Master>,
    regs: Regs,
    scl: (Gpio, usize),
    sda: (Gpio, usize),
    timing: (u8, u16, u8),
) -> Configured {
    // HAL sets up the pins using its kernel clock. Derive the register
    // values from the actual APB1 rate, rounding CCR up on inexact ratios.
    // The F103 HAL cannot represent GD32's extended PLL or 60 MHz PCLK1.
    let (freq, ccr, trise) = timing;
    regs.cr1().modify(|w| w.set_pe(false));
    regs.cr2().modify(|w| w.set_freq(freq));
    regs.ccr().write(|w| w.0 = ccr.into());
    regs.trise().modify(|w| w.set_trise(trise));
    regs.cr1().modify(|w| w.set_pe(true));
    let wires = Wires {
        regs,
        scl,
        sda,
        _set_up: set_up,
    };
    // No handler owns the HAL's event and error interrupts in blocking mode.
    use cortex_m::peripheral::NVIC;
    use embassy_stm32::{interrupt, pac};
    if regs == pac::I2C1 {
        NVIC::mask(interrupt::I2C1_EV);
        NVIC::mask(interrupt::I2C1_ER);
    }
    if regs == pac::I2C2 {
        NVIC::mask(interrupt::I2C2_EV);
        NVIC::mask(interrupt::I2C2_ER);
    }
    #[cfg(stm32f4)]
    if regs == pac::I2C3 {
        NVIC::mask(interrupt::I2C3_EV);
        NVIC::mask(interrupt::I2C3_ER);
    }
    Configured(wires)
}

/// Keep the controller and its recovery pins together through GD32 retiming.
pub(crate) struct Configured(Wires);
impl Configured {
    pub(crate) fn activate(self) -> Bus {
        Bus::new(self.0, u64::from(TIMEOUT_MS) * 1000)
    }
}
use super::BUS_TIMEOUT_MS as TIMEOUT_MS;
pub(crate) fn config(
    hz: u32,
    slew: embassy_stm32::gpio::Speed,
    _internal_pullups: bool,
) -> embassy_stm32::i2c::Config {
    let mut c = embassy_stm32::i2c::Config::default();
    c.frequency = embassy_stm32::time::Hertz(hz);
    c.timeout = embassy_time::Duration::from_millis(u64::from(TIMEOUT_MS));
    c.gpio_speed = slew;
    #[cfg(stm32f4)]
    {
        c.scl_pullup = _internal_pullups;
        c.sda_pullup = _internal_pullups;
    }
    c
}

pub(crate) trait Controller {
    const NUMBER: u8;
}

impl Controller for embassy_stm32::peripherals::I2C1 {
    const NUMBER: u8 = 1;
}
impl Controller for embassy_stm32::peripherals::I2C2 {
    const NUMBER: u8 = 2;
}
#[cfg(stm32f4)]
impl Controller for embassy_stm32::peripherals::I2C3 {
    const NUMBER: u8 = 3;
}

/// Bind the actual controller type to its precomputed bus timing. Keep
/// the discovery participants and electrical constraints out of flash.
pub(crate) fn timing<T: Controller + embassy_stm32::PeripheralType>(
    _: &embassy_stm32::Peri<'_, T>,
) -> (u8, u32, (u8, u16, u8)) {
    const {
        let bus = crate::clocks::timing::BUSES.i2c_port(T::NUMBER);
        (T::NUMBER, bus.hz(), bus.v1(crate::clocks::CLOCKS))
    }
}

// F1 and F4 have different HAL pin bounds. Expand with the concrete pins so
// the compiler can verify the route, including the F1 AFIO remap.
macro_rules! configure {
    ($bus:expr, $scl:expr, $sda:expr, $slew:expr, $pullups:expr $(,)?) => {{
        use crate::drivers::i2c;
        let (port, regs) = $bus;
        let scl = i2c::pin(&mut $scl);
        let sda = i2c::pin(&mut $sda);
        let (number, hz, timing) = i2c::timing(&port);
        let hal = embassy_stm32::i2c::I2c::new_blocking(
            port,
            $scl,
            $sda,
            i2c::config(hz, $slew, $pullups),
        );
        (number, i2c::configured(hal, regs, scl, sda, timing))
    }};
}
pub(crate) use configure;
