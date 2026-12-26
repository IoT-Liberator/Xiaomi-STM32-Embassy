//! Initialize every board through its pin map. Power and reset transitions
//! keep their board-specific order before the shared Ports value is returned.
#[cfg(feature = "mb3")]
use crate::drivers::contacts::TouchInput;
use crate::{
    board::wiring,
    clocks,
    drivers::{
        Oled, buzzer,
        contacts::{self, Line},
        fan, i2c,
        io::{self, Serial, UartIrqs, serial_config, spi_config},
        lights,
    },
    resources::*,
};
#[cfg(feature = "mb3")]
use core::mem::ManuallyDrop;
use embassy_stm32::{
    exti::TriggerEdge::Rising,
    gpio::{Level, Output, Speed},
    spi::Spi,
};

/// Claim the selected pins once before enabling interrupts.
// Retain this boundary for the register probe in sim/cortexsim/examples/check_elf.rs.
#[inline(never)]
pub fn init() -> Ports {
    let mut p = wiring::pins(clocks::take());
    #[cfg(feature = "polled-io")]
    let sensor = Output::new(p.sensor, wiring::SENSOR_START, Speed::Low);
    #[cfg(any(feature = "mb5", feature = "vb4", feature = "meb1"))]
    let rail = Output::new(p.rail, wiring::RAIL_START, Speed::Low);
    #[cfg(feature = "meb1")]
    let release = Output::new(p.release, Level::High, Speed::Low);
    #[cfg(feature = "vb4")]
    let buzzer_enable = Output::new(p.buzzer_enable, Level::Low, Speed::Low);

    let fan = fan::new(p.fan_timer, p.fan_pwm);
    let tach = Line::new_blocking(
        p.tach,
        p.tach_irq,
        embassy_stm32::gpio::Pull::None,
        contacts::tach_edge(),
    );
    // Latch the opening edge. The supervisor samples closure independently.
    let contact = Line::new_blocking(p.contact, p.contact_irq, wiring::CONTACT_PULL, Rising);
    #[cfg(any(feature = "mb5", feature = "vb4"))]
    let lid = Some(Line::new_blocking(
        p.lid,
        p.lid_irq,
        embassy_stm32::gpio::Pull::Up,
        Rising,
    ));
    #[cfg(any(feature = "meb1", feature = "za1", feature = "mb3"))]
    let lid = None;
    let key = Line::new_blocking(p.key, p.key_irq, wiring::KEY_PULL, wiring::KEY_EDGE);
    #[cfg(feature = "polled-io")]
    let other_keys = [
        #[cfg(not(feature = "meb1"))]
        Some(embassy_stm32::gpio::Input::new(p.key2, wiring::KEY_PULL)),
        #[cfg(feature = "meb1")]
        None,
        #[cfg(any(feature = "mb5", feature = "vb4"))]
        Some(embassy_stm32::gpio::Input::new(p.key3, wiring::KEY_PULL)),
        #[cfg(any(feature = "meb1", feature = "za1"))]
        None,
    ];

    let storage = i2c::configure!(p.storage, p.storage_scl, p.storage_sda, wiring::STORAGE_HZ);
    #[cfg(any(feature = "meb1", feature = "za1"))]
    let climate = i2c::configure!(p.climate, p.climate_scl, p.climate_sda, 100_000);
    #[cfg(feature = "mb3")]
    let touch = i2c::configure!(p.touch, p.touch_scl, p.touch_sda, 100_000);

    #[cfg(feature = "mb3")]
    let (sensor, idle_high, rfid_rst) = {
        // The SET line is driven only after the touch and storage buses are configured.
        // PC10 and PB9 have no task owner. Dropping their pins would float the lines.
        let sensor = Output::new(p.sensor, wiring::SENSOR_START, Speed::Low);
        let aux = ManuallyDrop::new(Output::new(p.sensor_aux, Level::High, Speed::Low));
        let reset = Output::new(p.rfid_rst, wiring::RFID_RESET_START, Speed::Low);
        let idle = ManuallyDrop::new(Output::new(p.idle_high, Level::High, Speed::Low));
        (sensor, [aux, idle], reset)
    };
    let oled_rst = Output::new(p.oled_rst, Level::Low, Speed::Low);
    #[cfg(feature = "polled-io")]
    let rfid_rst = Output::new(p.rfid_rst, wiring::RFID_RESET_START, Speed::Low);
    let oled = Oled {
        cs: Output::new(p.oled_cs, Level::High, Speed::Low),
        dc: Output::new(p.oled_dc, Level::Low, Speed::Low),
        spi: Spi::new_txonly(
            p.oled_spi,
            p.oled_sck,
            p.oled_mosi,
            p.oled_dma,
            io::DisplayIrq,
            spi_config(),
        ),
    };

    // 3H queues whole MIIO frames and the particle sensor identity request.
    const HOST: usize = if cfg!(feature = "mb3") { 1024 } else { 512 };
    const PM_TX: usize = if cfg!(feature = "mb3") { 16 } else { 8 };
    let (mi_tx, mi_rx) =
        cortex_m::singleton!(: ([u8;HOST],[u8;HOST]) = ([0;HOST],[0;HOST])).unwrap();
    let (pm_tx, pm_rx) =
        cortex_m::singleton!(: ([u8;PM_TX],[u8;128]) = ([0;PM_TX],[0;128])).unwrap();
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
    #[cfg(feature = "polled-io")]
    io::finish_pins();
    let storage = storage.activate();
    let motor = Some(Motor {
        fan,
        previous_pulses: 0,
        deadline: crate::drivers::supervisor_timer::SupervisorTimer::new(p.deadline),
        #[cfg(any(feature = "meb1", feature = "mb5", feature = "vb4"))]
        rail,
        #[cfg(feature = "meb1")]
        release,
        _tach: tach,
        contact,
        lid,
    });

    #[cfg(feature = "polled-io")]
    let storage = Bus::new(storage);
    #[cfg(any(feature = "meb1", feature = "za1"))]
    let climate = Bus::new(climate.activate());
    #[cfg(feature = "polled-io")]
    buzzer::init();
    let (pm_tx, pm_rx) = pm.split();
    Ports {
        motor,
        oled: Some(oled),
        oled_rst: Port { handle: oled_rst },
        rfid_rst: Port { handle: rfid_rst },
        miio: Port { handle: miio },
        pm_rx: Some(pm_rx),
        pm_tx: Port { handle: pm_tx },
        storage: Port { handle: storage },
        sensor: Port { handle: sensor },
        #[cfg(feature = "za1")]
        gestures,
        #[cfg(any(feature = "meb1", feature = "za1"))]
        climate,
        #[cfg(feature = "vb4")]
        buzzer_enable,
        #[cfg(feature = "polled-io")]
        light: lights::Light::new(),
        #[cfg(feature = "polled-io")]
        _reserved: p.reserved,
        #[cfg(feature = "polled-io")]
        key,
        #[cfg(feature = "polled-io")]
        other_keys,
        #[cfg(feature = "mb3")]
        _idle_high: idle_high,
        #[cfg(feature = "mb3")]
        touch_i2c: touch.activate(),
        #[cfg(feature = "mb3")]
        touch_irq: TouchInput(key),
        #[cfg(feature = "mb3")]
        buzzer: buzzer::Buzzer::new(p.buzzer_timer, p.buzzer),
        #[cfg(feature = "mb3")]
        aqi_leds: lights::AqiLeds::new(
            (p.red_timer, p.green_timer, p.orange_timer),
            (p.green, p.orange, p.red),
        ),
        #[cfg(feature = "mb3")]
        button: embassy_stm32::gpio::Input::new(p.rear_button, embassy_stm32::gpio::Pull::None),
    }
}
