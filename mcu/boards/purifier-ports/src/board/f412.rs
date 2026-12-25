//! Pins and peripherals of the boards with an STM32F412. The start has found the board.
use super::io::Port;
use super::*;

type Buffers = (
    (&'static mut [u8; 512], &'static mut [u8; 512]),
    (&'static mut [u8; 8], &'static mut [u8; 128]),
);

/// Send and receive buffers of the host and of the particle sensor.
fn buffers() -> Buffers {
    let (mi_tx, mi_rx) = cortex_m::singleton!(: ([u8;512],[u8;512]) = ([0;512],[0;512])).unwrap();
    let (pm_tx, pm_rx) = cortex_m::singleton!(: ([u8;8],[u8;128]) = ([0;8],[0;128])).unwrap();
    ((mi_tx, mi_rx), (pm_tx, pm_rx))
}

/// Claim pins, set clocks and start with the fan command disabled.
/// Call once, before scheduling any timer or using a bus.
// Retain the initialization boundary in optimized builds.
#[inline(never)]
pub fn init() -> Ports {
    let p = clocks::take();
    match kind() {
        Kind::Meb1 => elite(p),
        Kind::Mb3 => three(p),
        _ => four(p),
    }
}

/// The Elite.
// Apart from the others: with both families in one program it has a place of its own.
#[cfg_attr(feature = "uni", inline(never))]
fn elite(p: hal::Peripherals) -> Ports {
    use Level::{High, Low};
    use idle::{af, latch};
    // Initial levels. UV, plasma and ionizer start low.
    let reserved = [
        Some(af(p.PA11, 8)),
        Some(af(p.PA12, 8)), // USART6
        Some(af(p.PA7, 9)),  // TIM14 tone
        Some(af(p.PA9, 1)),
        Some(af(p.PA15, 1)),
        Some(af(p.PB10, 1)),
        Some(af(p.PC7, 3)),
        Some(af(p.PC8, 3)),
        Some(latch(p.PA1, Low)),
        Some(latch(p.PB1, High)),
        Some(latch(p.PC10, High)),
        Some(latch(p.PC13, High)),
        Some(latch(p.PC14, High)),
        Some(latch(p.PB3, Low)),  // UV
        Some(latch(p.PC11, Low)), // Plasma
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

    let ((mi_tx, mi_rx), (pm_tx, pm_rx)) = buffers();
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
        touch: None,
        fan,
        deadline: deadline::new(deadline::Free::Four(p.TIM4)),
        sensor,
        rail: Some(rail),
        release: Some(release),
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

/// The 4. Its timers and pins are those of the board with a GD32, but for a key and the
/// port of the particle sensor.
fn four(p: hal::Peripherals) -> Ports {
    use Level::{High, Low};
    use idle::{af, latch};
    // Initial levels. UV, plasma and ionizer start low.
    let reserved = [
        Some(af(p.PA2, 7)),
        Some(af(p.PA3, 7)), // USART2
        Some(af(p.PA6, 2)),
        Some(af(p.PA7, 2)),
        Some(af(p.PB0, 2)),
        Some(af(p.PC8, 3)), // TIM3, TIM8
        Some(latch(p.PA5, High)),
        Some(latch(p.PA11, High)),
        Some(latch(p.PC7, High)),
        Some(latch(p.PC13, Low)),
        None,
        None,
        None,
        None,
        None,
    ];
    let (sensor, rail) = (p.PA15, p.PC3);
    let sensor = Output::new(sensor, Low, Speed::Low);
    let rail = Output::new(rail, High, Speed::Low);
    let pwm_pin = PwmPinConfig {
        pull: Pull::None,
        output_type: OutputType::PushPull,
        speed: Speed::Low,
    };
    let mode = CountingMode::EdgeAlignedUp;
    let pwm = SimplePwm::new(
        p.TIM2,
        None,
        Some(PwmPin::new_with_config(p.PA1, pwm_pin)),
        None,
        None,
        Hertz(225),
        mode,
    );
    let fan = fan::new(fan::Pwm::Two(pwm));

    let tach = Line::new_blocking(p.PA0, p.EXTI0, Pull::None, Falling);

    // Latch the opening edge only. The supervisor samples the current
    // level independently so a closing edge never counts as a new opening.
    let (contact, lid, key, other_keys) = (
        Line::new_blocking(p.PB4, p.EXTI4, Pull::Up, Rising),
        Some(Line::new_blocking(p.PD2, p.EXTI2, Pull::Up, Rising)),
        Line::new_blocking(p.PB10, p.EXTI10, Pull::Up, Falling),
        [
            Some(Input::new(p.PC9, Pull::Up)),
            Some(Input::new(p.PC12, Pull::Up)),
        ],
    );

    let storage = I2c::new_blocking(p.I2C1, p.PB6, p.PB7, i2c_config(100_000));
    io::mask_blocking_i2c_irqs();

    let (dc, rst, rfid) = (p.PB14, p.PC6, p.PB8);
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

    let ((mi_tx, mi_rx), (pm_tx, pm_rx)) = buffers();
    let (mi, rx, tx) = (p.USART1, p.PA10, p.PA9);
    let miio = Serial::new(mi, rx, tx, mi_tx, mi_rx, UartIrqs, serial_config(115_200)).unwrap();
    let (pm, rx, tx) = (p.USART3, p.PC11, p.PC10);
    let pm = Serial::new(pm, rx, tx, pm_tx, pm_rx, UartIrqs, serial_config(9600)).unwrap();

    io::finish_pins();
    // Their clocks are final now.
    use hal::pac;
    let storage = bus::new(storage, pac::I2C1, (pac::GPIOB, 6), (pac::GPIOB, 7));
    buzzer::init();

    Ports {
        oled,
        oled_rst,
        rfid_rst,
        miio,
        pm,
        gestures: None,
        storage,
        climate: None,
        touch: None,
        fan,
        deadline: deadline::new(deadline::Free::Four(p.TIM4)),
        sensor,
        rail: Some(rail),
        release: None,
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

/// The 3H. PC2, which its original firmware switches with the motor, stays an input: its
/// role and polarity are not known.
fn three(p: hal::Peripherals) -> Ports {
    use Level::High;
    use idle::{af, latch};
    // Initial levels. UV, plasma and ionizer start low.
    let reserved = [
        Some(af(p.PA6, 2)),
        Some(af(p.PA7, 2)),
        Some(af(p.PB0, 2)),
        Some(af(p.PC8, 3)), // TIM3, TIM8
        Some(latch(p.PC10, High)),
        Some(latch(p.PB9, High)),
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
    ];
    let sensor = Output::new(p.PA15, High, Speed::Low);
    let pwm_pin = PwmPinConfig {
        pull: Pull::None,
        output_type: OutputType::PushPull,
        speed: Speed::Low,
    };
    let mode = CountingMode::EdgeAlignedUp;
    let pwm = SimplePwm::new(
        p.TIM2,
        None,
        Some(PwmPin::new_with_config(p.PA1, pwm_pin)),
        None,
        None,
        Hertz(225),
        mode,
    );
    let fan = fan::new(fan::Pwm::Two(pwm));

    let tach = Line::new_blocking(p.PA0, p.EXTI0, Pull::None, Falling);

    // Latch the opening edge only. The supervisor samples the current
    // level independently so a closing edge never counts as a new opening.
    let (contact, lid, key, other_keys) = (
        Line::new_blocking(p.PB4, p.EXTI4, Pull::None, Rising),
        None,
        Line::new_blocking(p.PC7, p.EXTI7, Pull::None, Rising),
        [Some(Input::new(p.PC12, Pull::None)), None],
    );

    let storage = I2c::new_blocking(p.I2C1, p.PB6, p.PB7, i2c_config(100_000));
    let touch = I2c::new_blocking(p.I2C3, p.PA8, p.PC9, i2c_config(100_000));
    io::mask_blocking_i2c_irqs();

    let (dc, rst, rfid) = (p.PB14, p.PC6, p.PB8);
    let oled_rst = Output::new(rst, Level::Low, Speed::Low);
    let rfid_rst = Output::new(rfid, Level::High, Speed::Low);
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

    let ((mi_tx, mi_rx), (pm_tx, pm_rx)) = buffers();
    let (mi, rx, tx) = (p.USART1, p.PA10, p.PA9);
    let miio = Serial::new(mi, rx, tx, mi_tx, mi_rx, UartIrqs, serial_config(115_200)).unwrap();
    let (pm, rx, tx) = (p.USART6, p.PA12, p.PA11);
    let pm = Serial::new(pm, rx, tx, pm_tx, pm_rx, UartIrqs, serial_config(9600)).unwrap();

    io::finish_pins();
    // Their clocks are final now.
    use hal::pac;
    let storage = bus::new(storage, pac::I2C1, (pac::GPIOB, 6), (pac::GPIOB, 7));
    let touch = bus::new(touch, pac::I2C3, (pac::GPIOA, 8), (pac::GPIOC, 9));
    buzzer::init();

    Ports {
        oled,
        oled_rst,
        rfid_rst,
        miio,
        pm,
        gestures: None,
        storage,
        climate: None,
        touch: Some(touch),
        fan,
        deadline: deadline::new(deadline::Free::Four(p.TIM4)),
        sensor,
        rail: None,
        release: None,
        buzzer: None,
        light: light::Light::new(),
        _tach: tach,
        _reserved: reserved,
        contact,
        lid,
        key,
        key_high: true,
        other_keys,
    }
}
