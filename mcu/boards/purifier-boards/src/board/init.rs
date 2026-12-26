//! Clocks, GPIO defaults and peripheral ownership for each board.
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
    #[cfg(feature = "meb1")]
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
    #[cfg(feature = "mb5")]
    let reserved = [
        af(p.PA2),
        idle::rx(p.PA3), // USART2
        af(p.PA6),
        af(p.PA7),
        af(p.PB0),
        af(p.PC8), // TIM3, TIM8
        latch(p.PA5, High),
        latch(p.PA11, High),
        latch(p.PC7, High),
        latch(p.PC13, Low),
    ];
    #[cfg(feature = "vb4")]
    let reserved = [
        af(p.PC12),
        idle::rx(p.PD2), // UART5
        af(p.PA9),
        af(p.PA10),
        af(p.PA11),
        af(p.PC9), // TIM1, TIM8
        latch(p.PA15, High),
        latch(p.PC8, High),
        latch(p.PB4, High),
        latch(p.PC13, Low),
    ];
    #[cfg(feature = "za1")]
    let reserved = [
        af(p.PA6),
        af(p.PA7),
        af(p.PB0),
        af(p.PB1),
        af(p.PC8), // TIM3, TIM8
        latch(p.PC2, High),
        latch(p.PC12, High),
    ];
    #[cfg(feature = "mb5")]
    let (sensor, rail) = (p.PA15, p.PC3);
    #[cfg(feature = "vb4")]
    let (sensor, rail) = (p.PA1, p.PB5);
    #[cfg(feature = "meb1")]
    let sensor = p.PA0;
    #[cfg(feature = "za1")]
    let sensor = p.PA15;
    let sensor = Output::new(sensor, Low, Speed::Low);
    #[cfg(any(feature = "mb5", feature = "vb4"))]
    let rail = Output::new(rail, High, Speed::Low);
    #[cfg(feature = "meb1")]
    let (rail, release) = (
        Output::new(p.PD2, Low, Speed::Low),
        Output::new(p.PC0, High, Speed::Low),
    );
    #[cfg(feature = "vb4")]
    let buzzer = Output::new(p.PB14, Low, Speed::Low);
    let pwm_pin = PwmPinConfig {
        #[cfg(feature = "meb1")]
        pull: Pull::None,
        output_type: OutputType::PushPull,
        speed: Speed::Low,
    };
    let mode = CountingMode::EdgeAlignedUp;
    #[cfg(feature = "meb1")]
    let pwm = SimplePwm::new(
        p.TIM3,
        None,
        Some(PwmPin::new_with_config(p.PB5, pwm_pin)),
        None,
        None,
        Hertz(225),
        mode,
    );
    #[cfg(any(feature = "mb5", feature = "za1"))]
    let pwm = SimplePwm::new::<hal::gpio::AfioRemap<0>>(
        p.TIM2,
        None,
        Some(PwmPin::new_with_config(p.PA1, pwm_pin)),
        None,
        None,
        Hertz(225),
        mode,
    );
    #[cfg(feature = "vb4")]
    let pwm = SimplePwm::new::<hal::gpio::AfioRemapBool<false>>(
        p.TIM4,
        None,
        None,
        Some(PwmPin::new_with_config(p.PB8, pwm_pin)),
        None,
        Hertz(225),
        mode,
    );
    let fan = fan::new(pwm);

    #[cfg(feature = "meb1")]
    let tach = Line::new_blocking(p.PB4, p.EXTI4, Pull::None, Falling);
    #[cfg(any(feature = "mb5", feature = "za1"))]
    let tach = Line::new_blocking(p.PA0, p.EXTI0, Pull::None, Falling);
    #[cfg(feature = "vb4")]
    let tach = Line::new_blocking(p.PB9, p.EXTI9, Pull::None, Falling);

    // Latch the opening edge only. The supervisor samples the current
    // level independently so a closing edge never counts as a new opening.
    #[cfg(feature = "meb1")]
    let (contact, lid, key, other_keys) = (
        Line::new_blocking(p.PA5, p.EXTI5, Pull::Up, Rising),
        None,
        Line::new_blocking(p.PA10, p.EXTI10, Pull::None, Falling),
        [None, None],
    );
    #[cfg(feature = "mb5")]
    let (contact, lid, key, other_keys) = (
        Line::new_blocking(p.PB4, p.EXTI4, Pull::Up, Rising),
        Some(Line::new_blocking(p.PD2, p.EXTI2, Pull::Up, Rising)),
        Line::new_blocking(p.PB10, p.EXTI10, Pull::Up, Falling),
        [
            Some(Input::new(p.PB11, Pull::Up)),
            Some(Input::new(p.PC12, Pull::Up)),
        ],
    );
    #[cfg(feature = "vb4")]
    let (contact, lid, key, other_keys) = (
        Line::new_blocking(p.PC4, p.EXTI4, Pull::Up, Rising),
        Some(Line::new_blocking(p.PA5, p.EXTI5, Pull::Up, Rising)),
        Line::new_blocking(p.PB7, p.EXTI7, Pull::Up, Falling),
        [
            Some(Input::new(p.PB6, Pull::Up)),
            Some(Input::new(p.PB0, Pull::Up)),
        ],
    );
    #[cfg(feature = "za1")]
    let (contact, lid, key, other_keys) = (
        Line::new_blocking(p.PB4, p.EXTI4, Pull::None, Rising),
        None,
        Line::new_blocking(p.PC7, p.EXTI7, Pull::None, Rising),
        [Some(Input::new(p.PC15, Pull::None)), None],
    );

    #[cfg(feature = "meb1")]
    let storage = I2c::new_blocking(p.I2C1, p.PB8, p.PB9, i2c_config(400_000));
    #[cfg(feature = "meb1")]
    let climate = I2c::new_blocking(p.I2C3, p.PA8, p.PC9, i2c_config(100_000));
    #[cfg(any(feature = "mb5", feature = "za1"))]
    let storage = I2c::new_blocking(p.I2C1, p.PB6, p.PB7, i2c_config(100_000));
    #[cfg(feature = "vb4")]
    let storage = I2c::new_blocking(p.I2C2, p.PB10, p.PB11, i2c_config(100_000));
    #[cfg(feature = "za1")]
    let climate = I2c::new_blocking(p.I2C2, p.PB10, p.PB11, i2c_config(100_000));
    io::mask_blocking_i2c_irqs();

    #[cfg(feature = "meb1")]
    let (dc, rst, rfid) = (p.PC6, p.PB14, p.PC12);
    #[cfg(any(feature = "mb5", feature = "za1"))]
    let (dc, rst, rfid) = (p.PB14, p.PC6, p.PB8);
    #[cfg(feature = "vb4")]
    let (dc, rst, rfid) = (p.PC6, p.PC7, p.PB2);
    let oled_rst = Output::new(rst, Level::Low, Speed::Low);
    let rfid_rst = Output::new(rfid, Level::Low, Speed::Low);
    let oled = Oled {
        cs: Output::new(p.PB12, Level::High, Speed::Low),
        dc: Output::new(dc, Level::Low, Speed::Low),
        spi: Spi::new_txonly(
            p.SPI2,
            p.PB13,
            p.PB15,
            #[cfg(feature = "meb1")]
            p.DMA1_CH4,
            #[cfg(not(feature = "meb1"))]
            p.DMA1_CH5,
            interrupts::DisplayIrq,
            spi_config(),
        ),
    };

    let (mi_tx, mi_rx) = cortex_m::singleton!(: ([u8;512],[u8;512]) = ([0;512],[0;512])).unwrap();
    let (pm_tx, pm_rx) = cortex_m::singleton!(: ([u8;8],[u8;128]) = ([0;8],[0;128])).unwrap();
    #[cfg(feature = "meb1")]
    let (mi, rx, tx) = (p.USART1, p.PB7, p.PB6);
    #[cfg(feature = "mb5")]
    let (mi, rx, tx) = (p.USART1, p.PA10, p.PA9);
    #[cfg(feature = "vb4")]
    let (mi, rx, tx) = (p.UART4, p.PC11, p.PC10);
    #[cfg(feature = "za1")]
    let (mi, rx, tx) = (p.USART2, p.PA3, p.PA2);
    let miio = Serial::new(mi, rx, tx, mi_tx, mi_rx, UartIrqs, serial_config(115_200)).unwrap();
    #[cfg(any(feature = "meb1", feature = "vb4"))]
    let (pm, rx, tx) = (p.USART2, p.PA3, p.PA2);
    #[cfg(any(feature = "mb5", feature = "za1"))]
    let (pm, rx, tx) = (p.UART4, p.PC11, p.PC10);
    let pm = Serial::new(pm, rx, tx, pm_tx, pm_rx, UartIrqs, serial_config(9600)).unwrap();
    #[cfg(feature = "za1")]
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

    #[cfg(any(feature = "vb4", feature = "za1"))]
    io::retime();
    io::finish_pins();
    // Their clocks are final now.
    use hal::pac;
    #[cfg(feature = "meb1")]
    let (storage, climate) = (
        bus::new(storage, pac::I2C1, (pac::GPIOB, 8), (pac::GPIOB, 9)),
        bus::new(climate, pac::I2C3, (pac::GPIOA, 8), (pac::GPIOC, 9)),
    );
    #[cfg(any(feature = "mb5", feature = "za1"))]
    let storage = bus::new(storage, pac::I2C1, (pac::GPIOB, 6), (pac::GPIOB, 7));
    #[cfg(feature = "vb4")]
    let storage = bus::new(storage, pac::I2C2, (pac::GPIOB, 10), (pac::GPIOB, 11));
    #[cfg(feature = "za1")]
    let climate = bus::new(climate, pac::I2C2, (pac::GPIOB, 10), (pac::GPIOB, 11));
    buzzer::init();

    let (pm_tx, pm_rx) = pm.split();
    Ports {
        oled: Some(oled),
        motor: Some(Motor {
            fan,
            #[cfg(feature = "vb4")]
            deadline: crate::sup_tick::SupTick::new(p.TIM3),
            #[cfg(not(feature = "vb4"))]
            deadline: crate::sup_tick::SupTick::new(p.TIM4),
            #[cfg(not(feature = "za1"))]
            rail,
            #[cfg(feature = "meb1")]
            release,
            _tach: tach,
            contact,
            lid,
        }),
        oled_rst,
        rfid_rst,
        miio,
        pm_rx: Some(pm_rx),
        _pm_tx: pm_tx,
        #[cfg(feature = "za1")]
        gestures,
        storage,
        #[cfg(any(feature = "meb1", feature = "za1"))]
        climate,
        sensor,
        #[cfg(feature = "vb4")]
        buzzer,
        light: light::Light::new(),
        _reserved: reserved,
        key,
        other_keys,
    }
}
