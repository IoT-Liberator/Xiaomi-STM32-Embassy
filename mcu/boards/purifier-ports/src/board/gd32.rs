//! Pins and peripherals of 4, 4 Pro and Smartmi. The start has found the board.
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
        Kind::Mb5 => four(p),
        Kind::Vb4 => pro(p),
        _ => smartmi(p),
    }
}

/// The 4.
fn four(p: hal::Peripherals) -> Ports {
    use Level::{High, Low};
    use idle::{af, latch};
    // Initial levels. UV, plasma and ionizer start low.
    let reserved = [
        Some(af(p.PA2)),
        Some(idle::rx(p.PA3)),
        Some(af(p.PA6)),
        Some(af(p.PA7)),
        Some(af(p.PB0)),
        Some(af(p.PC8)),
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
        output_type: OutputType::PushPull,
        speed: Speed::Low,
    };
    let mode = CountingMode::EdgeAlignedUp;
    let pwm = SimplePwm::new::<hal::gpio::AfioRemap<0>>(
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
            Some(Input::new(p.PB11, Pull::Up)),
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
    let (pm, rx, tx) = (p.UART4, p.PC11, p.PC10);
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

/// The 4 Pro.
fn pro(p: hal::Peripherals) -> Ports {
    use Level::{High, Low};
    use idle::{af, latch};
    // Initial levels. UV, plasma and ionizer start low.
    let reserved = [
        Some(af(p.PC12)),
        Some(idle::rx(p.PD2)),
        Some(af(p.PA9)),
        Some(af(p.PA10)),
        Some(af(p.PA11)),
        Some(af(p.PC9)),
        Some(latch(p.PA15, High)),
        Some(latch(p.PC8, High)),
        Some(latch(p.PB4, High)),
        Some(latch(p.PC13, Low)),
        None,
        None,
        None,
        None,
        None,
    ];
    let (sensor, rail) = (p.PA1, p.PB5);
    let sensor = Output::new(sensor, Low, Speed::Low);
    let rail = Output::new(rail, High, Speed::Low);
    let buzzer = Output::new(p.PB14, Low, Speed::Low);
    let pwm_pin = PwmPinConfig {
        output_type: OutputType::PushPull,
        speed: Speed::Low,
    };
    let mode = CountingMode::EdgeAlignedUp;
    let pwm = SimplePwm::new::<hal::gpio::AfioRemapBool<false>>(
        p.TIM4,
        None,
        None,
        Some(PwmPin::new_with_config(p.PB8, pwm_pin)),
        None,
        Hertz(225),
        mode,
    );
    let fan = fan::new(fan::Pwm::Four(pwm));

    let tach = Line::new_blocking(p.PB9, p.EXTI9, Pull::None, Falling);

    // Latch the opening edge only. The supervisor samples the current
    // level independently so a closing edge never counts as a new opening.
    let (contact, lid, key, other_keys) = (
        Line::new_blocking(p.PC4, p.EXTI4, Pull::Up, Rising),
        Some(Line::new_blocking(p.PA5, p.EXTI5, Pull::Up, Rising)),
        Line::new_blocking(p.PB7, p.EXTI7, Pull::Up, Falling),
        [
            Some(Input::new(p.PB6, Pull::Up)),
            Some(Input::new(p.PB0, Pull::Up)),
        ],
    );

    let storage = I2c::new_blocking(p.I2C2, p.PB10, p.PB11, i2c_config(100_000));
    io::mask_blocking_i2c_irqs();

    let (dc, rst, rfid) = (p.PC6, p.PC7, p.PB2);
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
    let (mi, rx, tx) = (p.UART4, p.PC11, p.PC10);
    let miio = Serial::new(mi, rx, tx, mi_tx, mi_rx, UartIrqs, serial_config(115_200)).unwrap();
    let (pm, rx, tx) = (p.USART2, p.PA3, p.PA2);
    let pm = Serial::new(pm, rx, tx, pm_tx, pm_rx, UartIrqs, serial_config(9600)).unwrap();

    io::retime();
    io::finish_pins();
    // Their clocks are final now.
    use hal::pac;
    let storage = bus::new(storage, pac::I2C2, (pac::GPIOB, 10), (pac::GPIOB, 11));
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
        deadline: deadline::new(deadline::Free::Three(p.TIM3)),
        sensor,
        rail: Some(rail),
        release: None,
        buzzer: Some(buzzer),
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

/// The Smartmi.
// Apart from the others: with both families in one program it has a place of its own.
#[cfg_attr(feature = "uni", inline(never))]
fn smartmi(p: hal::Peripherals) -> Ports {
    use Level::{High, Low};
    use idle::{af, latch};
    // Initial levels. UV, plasma and ionizer start low.
    let reserved = [
        Some(af(p.PA6)),
        Some(af(p.PA7)),
        Some(af(p.PB0)),
        Some(af(p.PB1)),
        Some(af(p.PC8)),
        Some(latch(p.PC2, High)),
        Some(latch(p.PC12, High)),
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
    ];
    let sensor = p.PA15;
    let sensor = Output::new(sensor, Low, Speed::Low);
    let pwm_pin = PwmPinConfig {
        output_type: OutputType::PushPull,
        speed: Speed::Low,
    };
    let mode = CountingMode::EdgeAlignedUp;
    let pwm = SimplePwm::new::<hal::gpio::AfioRemap<0>>(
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
        [Some(Input::new(p.PC15, Pull::None)), None],
    );

    let storage = I2c::new_blocking(p.I2C1, p.PB6, p.PB7, i2c_config(100_000));
    let climate = I2c::new_blocking(p.I2C2, p.PB10, p.PB11, i2c_config(100_000));
    io::mask_blocking_i2c_irqs();

    let (dc, rst, rfid) = (p.PB14, p.PC6, p.PB8);
    let oled_rst = Output::new(rst, Level::Low, Speed::Low);
    let rfid_rst = Output::new(rfid, Level::Low, Speed::Low);
    let oled = Oled {
        cs: Output::new(p.PB12, Level::High, Speed::Low),
        dc: Output::new(dc, Level::Low, Speed::Low),
        spi: Port::Dma(Spi::new_txonly(
            p.SPI2,
            p.PB13,
            p.PB15,
            p.DMA1_CH5,
            interrupts::DisplayIrq,
            spi_config(),
        )),
    };

    let ((mi_tx, mi_rx), (pm_tx, pm_rx)) = buffers();
    let (mi, rx, tx) = (p.USART2, p.PA3, p.PA2);
    let miio = Serial::new(mi, rx, tx, mi_tx, mi_rx, UartIrqs, serial_config(115_200)).unwrap();
    let (pm, rx, tx) = (p.UART4, p.PC11, p.PC10);
    let pm = Serial::new(pm, rx, tx, pm_tx, pm_rx, UartIrqs, serial_config(9600)).unwrap();
    let gestures = {
        let (gtx, grx) = cortex_m::singleton!(: ([u8;8],[u8;64]) = ([0;8],[0;64])).unwrap();
        Serial::new(
            p.USART1,
            p.PA10,
            p.PA9,
            gtx,
            grx,
            UartIrqs,
            serial_config(9600),
        )
        .unwrap()
    };

    io::retime();
    io::finish_pins();
    // Their clocks are final now.
    use hal::pac;
    let storage = bus::new(storage, pac::I2C1, (pac::GPIOB, 6), (pac::GPIOB, 7));
    let climate = bus::new(climate, pac::I2C2, (pac::GPIOB, 10), (pac::GPIOB, 11));
    buzzer::init();

    Ports {
        oled,
        oled_rst,
        rfid_rst,
        miio,
        pm,
        gestures: Some(gestures),
        storage,
        climate: Some(climate),
        touch: None,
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
