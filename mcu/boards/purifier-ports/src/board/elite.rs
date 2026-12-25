//! Pins and peripherals of the Elite.
use super::io::Port;
use super::*;

/// Claim pins, set clocks and start with the fan command disabled.
/// Call once, before scheduling any timer or using a bus.
// Retain the initialization boundary in optimized builds.
#[inline(never)]
pub fn init() -> Ports {
    let p = clocks::take();
    use Level::{High, Low};
    use idle::{af, latch};
    // Initial levels. UV, plasma and ionizer start low.
    let reserved = [
        af(p.PA11, 8),
        af(p.PA12, 8), // USART6
        af(p.PA7, 9),  // TIM14 tone
        af(p.PA9, 1),
        af(p.PA15, 1),
        af(p.PB10, 1),
        af(p.PC7, 3),
        af(p.PC8, 3),
        latch(p.PA1, Low),
        latch(p.PB1, High),
        latch(p.PC10, High),
        latch(p.PC13, High),
        latch(p.PC14, High),
        latch(p.PB3, Low),  // UV
        latch(p.PC11, Low), // Plasma
    ];
    let sensor = p.PA0;
    let sensor = Output::new(sensor, Low, Speed::Low);
    let (rail, release) = (
        Output::new(p.PD2, Low, Speed::Low),
        Output::new(p.PC0, High, Speed::Low),
    );
    let pwm_pin = PwmPinConfig {
        pull: Pull::None,
        output_type: OutputType::PushPull,
        speed: Speed::Low,
    };
    let mode = CountingMode::EdgeAlignedUp;
    let pwm = SimplePwm::new(
        p.TIM3,
        None,
        Some(PwmPin::new_with_config(p.PB5, pwm_pin)),
        None,
        None,
        Hertz(225),
        mode,
    );
    let fan = fan::new(fan::Pwm::Three(pwm));

    let tach = Line::new_blocking(p.PB4, p.EXTI4, Pull::None, Falling);

    // Latch the opening edge only. The supervisor samples the current
    // level independently so a closing edge never counts as a new opening.
    let (contact, lid, key, other_keys) = (
        Line::new_blocking(p.PA5, p.EXTI5, Pull::Up, Rising),
        None,
        Line::new_blocking(p.PA10, p.EXTI10, Pull::None, Falling),
        [None, None],
    );

    let storage = I2c::new_blocking(p.I2C1, p.PB8, p.PB9, i2c_config(400_000));
    let climate = I2c::new_blocking(p.I2C3, p.PA8, p.PC9, i2c_config(100_000));
    io::mask_blocking_i2c_irqs();

    let (dc, rst, rfid) = (p.PC6, p.PB14, p.PC12);
    let oled_rst = Output::new(rst, Level::Low, Speed::Low);
    let rfid_rst = Output::new(rfid, Level::Low, Speed::Low);
    let oled = Oled {
        cs: Output::new(p.PB12, Level::High, Speed::Low),
        dc: Output::new(dc, Level::Low, Speed::Low),
        spi: Port::Polled(Spi::new_blocking_txonly(
            p.SPI2,
            p.PB13,
            p.PB15,
            spi_config(),
        )),
    };

    let (mi_tx, mi_rx) = cortex_m::singleton!(: ([u8;512],[u8;512]) = ([0;512],[0;512])).unwrap();
    let (pm_tx, pm_rx) = cortex_m::singleton!(: ([u8;8],[u8;128]) = ([0;8],[0;128])).unwrap();
    let (mi, rx, tx) = (p.USART1, p.PB7, p.PB6);
    let miio = Serial::new(mi, rx, tx, mi_tx, mi_rx, UartIrqs, serial_config(115_200)).unwrap();
    let (pm, rx, tx) = (p.USART2, p.PA3, p.PA2);
    let pm = Serial::new(pm, rx, tx, pm_tx, pm_rx, UartIrqs, serial_config(9600)).unwrap();

    io::finish_pins();
    // Their clocks are final now.
    use hal::pac;
    let (storage, climate) = (
        bus::new(storage, pac::I2C1, (pac::GPIOB, 8), (pac::GPIOB, 9)),
        bus::new(climate, pac::I2C3, (pac::GPIOA, 8), (pac::GPIOC, 9)),
    );
    buzzer::init();

    Ports {
        oled,
        oled_rst,
        rfid_rst,
        miio,
        pm,
        gestures: None,
        storage,
        climate: Some(climate),
        fan,
        deadline: deadline::new(deadline::Free::Four(p.TIM4)),
        sensor,
        rail: Some(rail),
        release,
        buzzer: None,
        light: light::Light::new(),
        _tach: tach,
        _reserved: reserved,
        contact,
        lid,
        key,
        key_high: false,
        other_keys,
    }
}
