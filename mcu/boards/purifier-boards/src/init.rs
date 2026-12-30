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
    #[cfg(any(feature = "mb5", feature = "vb4", feature = "meb1", feature = "za1"))]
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
    #[cfg(any(feature = "mb5", feature = "vb4", feature = "za1"))]
    let key2 = embassy_stm32::gpio::Input::new(p.key2, wiring::KEY_PULL);
    #[cfg(any(feature = "mb5", feature = "vb4"))]
    let key3 = embassy_stm32::gpio::Input::new(p.key3, wiring::KEY_PULL);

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
    #[cfg(any(feature = "mb5", feature = "vb4", feature = "meb1", feature = "za1"))]
    let rfid_rst = Output::new(p.rfid_rst, wiring::RFID_RESET_START, Speed::Low);
    let oled = Oled {
        reset: oled_rst,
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

    const HOST: usize = wiring::HOST_BUFFER;
    const PM_TX: usize = 64;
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
    #[cfg(any(feature = "meb1", not(stm32f4)))]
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
        #[cfg(feature = "meb1")]
        supply: Default::default(),
        _tach: tach,
        contact,
        lid,
    });

    #[cfg(feature = "note-sequencer")]
    buzzer::init();
    let (pm_tx, pm_rx) = pm.split();
    Ports {
        motor,
        oled: Some(oled),
        rfid_rst: Some(rfid_rst),
        miio: Some(miio),
        pm_rx: Some(pm_rx),
        pm_tx: Some(pm_tx),
        storage: Some(storage),
        sensor,

        #[cfg(any(feature = "meb1", feature = "za1"))]
        climate: Some(climate.activate()),
        speaker: Some(Speaker {
            #[cfg(feature = "vb4")]
            enable: buzzer_enable,
            #[cfg(not(feature = "note-sequencer"))]
            gate: buzzer::Buzzer::new(p.buzzer_timer, p.buzzer),
        }),
        _reserved: p.reserved,
        #[cfg(feature = "mb3")]
        keys: Some(KeyInputs {
            touch_i2c: touch.activate(),
            touch_irq: TouchInput(key),
            button: embassy_stm32::gpio::Input::new(p.rear_button, embassy_stm32::gpio::Pull::None),
        }),
        #[cfg(feature = "meb1")]
        keys: Some(KeyInputs {
            key,
            other_keys: [None, None],
        }),
        #[cfg(any(feature = "mb5", feature = "vb4"))]
        keys: Some(KeyInputs {
            key,
            other_keys: [Some(key2), Some(key3)],
        }),
        #[cfg(feature = "za1")]
        keys: Some(KeyInputs {
            key,
            other_keys: [Some(key2), None],
            gestures,
        }),
        #[cfg(feature = "mb3")]
        _idle_high: idle_high,
        light: lights::Light::new(
            #[cfg(feature = "mb3")]
            lights::Channels {
                _timers: (p.red_timer, p.green_timer, p.orange_timer),
                _pins: (p.green, p.orange, p.red),
            },
        ),
    }
}
