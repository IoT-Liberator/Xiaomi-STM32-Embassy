//! Shared startup sequence. See meb1.rs (Elite), mb5.rs (4), vb4.rs (4 Pro)
//! and za1.rs (Smartmi) for the pin assignments and electrical defaults.
#[cfg(feature = "mb5")]
use super::mb5 as wiring;
#[cfg(feature = "meb1")]
use super::meb1 as wiring;
#[cfg(feature = "vb4")]
use super::vb4 as wiring;
#[cfg(feature = "za1")]
use super::za1 as wiring;
use super::{
    Level, Line, Motor, Oled, Output, Ports, Serial, bus, buzzer, fan, interrupts,
    interrupts::UartIrqs,
    io,
    io::{i2c_config, serial_config, spi_config},
    light,
};
use embassy_stm32::{
    exti::TriggerEdge::{Falling, Rising},
    gpio::{OutputType, Pull, Speed},
    i2c::I2c,
    spi::Spi,
    time::Hertz,
    timer::{
        low_level::CountingMode,
        simple_pwm::{PwmPin, PwmPinConfig, SimplePwm},
    },
};

// Name each HAL token by function while retaining its concrete type. This lets
// the HAL check pin routing and prevents claiming the same pin twice. Recovery
// must drive the same I2C controller the HAL sets up, even after clock changes.
macro_rules! pinout {
    (reserve($p:ident) $reserved:expr,
     i2c { $($bus:ident: $controller:ident),+ }
     $($name:ident: $pin:ident),+ $(,)?) => {
        use embassy_stm32::{Peri, pac, peripherals};

        pub(super) struct Pins {
            pub(super) reserved: super::idle::Reserved,
            $(pub(super) $bus: (Peri<'static, peripherals::$controller>, pac::i2c::I2c),)+
            $(pub(super) $name: Peri<'static, peripherals::$pin>,)+
        }

        pub(super) fn take() -> Pins {
            let $p = super::clocks::take();
            Pins {
                reserved: $reserved,
                $($bus: ($p.$controller, pac::$controller),)+
                $($name: $p.$pin,)+
            }
        }
    };
}
pub(super) use pinout;

/// Claim pins, set clocks and start with the fan command disabled.
/// Call once, before scheduling any timer or using a bus.
// Retain the initialization boundary in optimized builds for check_elf.py.
#[inline(never)]
pub fn init() -> Ports {
    let mut p = wiring::take();
    let sensor = Output::new(p.sensor, Level::Low, Speed::Low);
    #[cfg(not(feature = "za1"))]
    let rail = Output::new(p.rail, wiring::RAIL_START, Speed::Low);
    #[cfg(feature = "meb1")]
    let release = Output::new(p.release, Level::High, Speed::Low);
    #[cfg(feature = "vb4")]
    let buzzer = Output::new(p.buzzer, Level::Low, Speed::Low);
    let pwm_pin = PwmPinConfig {
        #[cfg(feature = "meb1")]
        pull: Pull::None,
        output_type: OutputType::PushPull,
        speed: Speed::Low,
    };
    #[cfg(feature = "meb1")]
    let pin = PwmPin::new_with_config(p.fan_pwm, pwm_pin);
    #[cfg(any(feature = "mb5", feature = "za1"))]
    let pin =
        PwmPin::<_, _, embassy_stm32::gpio::AfioRemap<0>>::new_with_config(p.fan_pwm, pwm_pin);
    #[cfg(feature = "vb4")]
    let pin = PwmPin::<_, _, embassy_stm32::gpio::AfioRemapBool<false>>::new_with_config(
        p.fan_pwm, pwm_pin,
    );
    #[cfg(feature = "vb4")]
    let (ch2, ch3) = (None, Some(pin));
    #[cfg(not(feature = "vb4"))]
    let (ch2, ch3) = (Some(pin), None);
    let fan = fan::new(SimplePwm::new(
        p.fan_timer,
        None,
        ch2,
        ch3,
        None,
        Hertz(225),
        CountingMode::EdgeAlignedUp,
    ));
    let tach = Line::new_blocking(p.tach, p.tach_irq, Pull::None, Falling);

    // Latch the opening edge only. The supervisor samples the current
    // level independently so a closing edge never counts as a new opening.
    let contact = Line::new_blocking(p.contact, p.contact_irq, wiring::CONTACT_PULL, Rising);
    #[cfg(any(feature = "mb5", feature = "vb4"))]
    let lid = Some(Line::new_blocking(p.lid, p.lid_irq, Pull::Up, Rising));
    #[cfg(any(feature = "meb1", feature = "za1"))]
    let lid = None;
    let key = Line::new_blocking(p.key, p.key_irq, wiring::KEY_PULL, wiring::KEY_EDGE);
    let other_keys = [
        #[cfg(not(feature = "meb1"))]
        Some(super::Input::new(p.key2, wiring::KEY_PULL)),
        #[cfg(feature = "meb1")]
        None,
        #[cfg(any(feature = "mb5", feature = "vb4"))]
        Some(super::Input::new(p.key3, wiring::KEY_PULL)),
        #[cfg(any(feature = "meb1", feature = "za1"))]
        None,
    ];

    let (storage_port, storage_regs) = p.storage;
    let (storage_scl, storage_sda) = (bus::pin(&mut p.storage_scl), bus::pin(&mut p.storage_sda));
    let storage = I2c::new_blocking(
        storage_port,
        p.storage_scl,
        p.storage_sda,
        i2c_config(wiring::STORAGE_HZ),
    );
    #[cfg(any(feature = "meb1", feature = "za1"))]
    let (climate_port, climate_regs) = p.climate;
    #[cfg(any(feature = "meb1", feature = "za1"))]
    let (climate_scl, climate_sda) = (bus::pin(&mut p.climate_scl), bus::pin(&mut p.climate_sda));
    #[cfg(any(feature = "meb1", feature = "za1"))]
    let climate = I2c::new_blocking(
        climate_port,
        p.climate_scl,
        p.climate_sda,
        i2c_config(100_000),
    );
    io::mask_blocking_i2c_irqs();

    let oled_rst = Output::new(p.oled_rst, Level::Low, Speed::Low);
    let rfid_rst = Output::new(p.rfid_rst, Level::Low, Speed::Low);
    let oled = Oled {
        cs: Output::new(p.oled_cs, Level::High, Speed::Low),
        dc: Output::new(p.oled_dc, Level::Low, Speed::Low),
        spi: Spi::new_txonly(
            p.oled_spi,
            p.oled_sck,
            p.oled_mosi,
            p.oled_dma,
            interrupts::DisplayIrq,
            spi_config(),
        ),
    };

    let (mi_tx, mi_rx) = cortex_m::singleton!(: ([u8;512],[u8;512]) = ([0;512],[0;512])).unwrap();
    let (pm_tx, pm_rx) = cortex_m::singleton!(: ([u8;8],[u8;128]) = ([0;8],[0;128])).unwrap();
    let miio = Serial::new(
        p.miio,
        p.miio_rx,
        p.miio_tx,
        mi_tx,
        mi_rx,
        UartIrqs,
        serial_config(115_200),
    )
    .unwrap();
    let pm = Serial::new(
        p.pm,
        p.pm_rx,
        p.pm_tx,
        pm_tx,
        pm_rx,
        UartIrqs,
        serial_config(9600),
    )
    .unwrap();
    #[cfg(feature = "za1")]
    let gestures = {
        let (gtx, grx) = cortex_m::singleton!(: ([u8;8],[u8;64]) = ([0;8],[0;64])).unwrap();
        Serial::new(
            p.gestures,
            p.gestures_rx,
            p.gestures_tx,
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
    let storage = bus::new(storage, storage_regs, storage_scl, storage_sda);
    #[cfg(any(feature = "meb1", feature = "za1"))]
    let climate = bus::new(climate, climate_regs, climate_scl, climate_sda);
    buzzer::init();

    let (pm_tx, pm_rx) = pm.split();
    Ports {
        oled: Some(oled),
        motor: Some(Motor {
            fan,
            deadline: crate::sup_tick::SupTick::new(p.deadline),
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
        _reserved: p.reserved,
        key,
        other_keys,
    }
}
