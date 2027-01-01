//! Initialize every board through its pin map. Power and reset transitions
//! keep their board-specific order before the shared Ports value is returned.
#[cfg(feature = "wiring-ac-m6-b01")]
use crate::drivers::contacts::TouchInput;
use crate::{
    board::{
        ACTIVE_CONTACTS,
        wiring::{self, UartIrqs},
    },
    clocks,
    drivers::{
        buzzer,
        contacts::{self, Line},
        fan,
        io::{Serial, serial_config},
        lights,
    },
    resources::*,
};
#[cfg(feature = "wiring-ac-m6-b01")]
use core::mem::ManuallyDrop;
#[cfg(any(
    feature = "wiring-ac-m6-b01",
    feature = "wiring-ac-m15-sc-b01",
    feature = "wiring-meb1"
))]
use embassy_stm32::gpio::Level;
use embassy_stm32::{
    exti::TriggerEdge,
    gpio::{Output, Speed},
};

const fn opening_edge(level: purifier_profiles::boards::OpenLevel) -> TriggerEdge {
    match level {
        purifier_profiles::boards::OpenLevel::Low => TriggerEdge::Falling,
        purifier_profiles::boards::OpenLevel::High => TriggerEdge::Rising,
    }
}

/// Claim the selected pins once before enabling interrupts.
// Retain this boundary for the register probe in sim/cortexsim/examples/check_elf.rs.
#[inline(never)]
pub fn init() -> Ports {
    let p = wiring::pins(clocks::take());
    #[cfg(any(
        feature = "wiring-mb5",
        feature = "wiring-ac-m15-sc-b01",
        feature = "wiring-meb1",
        feature = "wiring-za1"
    ))]
    let sensor = Output::new(p.sensor, wiring::SENSOR_START, Speed::Low);
    #[cfg(any(
        feature = "wiring-mb5",
        feature = "wiring-ac-m15-sc-b01",
        feature = "wiring-meb1"
    ))]
    let rail = Output::new(p.rail, wiring::RAIL_START, Speed::Low);
    #[cfg(feature = "wiring-meb1")]
    let release = Output::new(p.release, Level::High, Speed::Low);
    #[cfg(feature = "wiring-ac-m15-sc-b01")]
    let buzzer_enable = Output::new(p.buzzer_enable, Level::Low, Speed::Low);

    let fan = fan::new(p.fan_timer, p.fan_pwm);
    let tach = Line::new_blocking(
        p.tach,
        p.tach_irq,
        embassy_stm32::gpio::Pull::None,
        contacts::tach_edge(),
    );
    // Latch the opening edge. The supervisor samples closure independently.
    let contact = Line::new_blocking(
        p.contact,
        p.contact_irq,
        wiring::CONTACT_PULL,
        opening_edge(ACTIVE_CONTACTS.door),
    );
    #[cfg(any(feature = "wiring-mb5", feature = "wiring-ac-m15-sc-b01"))]
    let lid = Some(Line::new_blocking(
        p.lid,
        p.lid_irq,
        embassy_stm32::gpio::Pull::Up,
        opening_edge(const { ACTIVE_CONTACTS.lid.expect("upper lid route") }),
    ));
    #[cfg(any(
        feature = "wiring-meb1",
        feature = "wiring-za1",
        feature = "wiring-ac-m6-b01"
    ))]
    let lid = {
        const { assert!(ACTIVE_CONTACTS.lid.is_none(), "unrouted upper lid contact") };
        None
    };
    let key = Line::new_blocking(p.key, p.key_irq, wiring::KEY_PULL, wiring::KEY_EDGE);
    #[cfg(any(
        feature = "wiring-mb5",
        feature = "wiring-ac-m15-sc-b01",
        feature = "wiring-za1"
    ))]
    let key2 = embassy_stm32::gpio::Input::new(p.key2, wiring::KEY_PULL);
    #[cfg(any(feature = "wiring-mb5", feature = "wiring-ac-m15-sc-b01"))]
    let key3 = embassy_stm32::gpio::Input::new(p.key3, wiring::KEY_PULL);

    let [first_i2c, second_i2c] = wiring::configure_i2c(p.i2c);

    #[cfg(feature = "wiring-ac-m6-b01")]
    let (sensor, idle_high, rfid_rst) = {
        // The SET line is driven only after the touch and storage buses are configured.
        // PC10 and PB9 have no task owner. Dropping their pins would float the lines.
        let sensor = Output::new(p.sensor, wiring::SENSOR_START, Speed::Low);
        let aux = ManuallyDrop::new(Output::new(
            p.sensor_aux,
            wiring::SENSOR_AUX_START,
            Speed::Low,
        ));
        let reset = p
            .reader_reset
            .map(|(pin, level)| Output::new(pin, level, Speed::Low));
        let idle = ManuallyDrop::new(Output::new(p.idle_high, Level::High, Speed::Low));
        (sensor, [aux, idle], reset)
    };
    let prepared_display = wiring::prepare_display(p.display);
    #[cfg(any(
        feature = "wiring-mb5",
        feature = "wiring-ac-m15-sc-b01",
        feature = "wiring-meb1",
        feature = "wiring-za1"
    ))]
    let rfid_rst = p
        .reader_reset
        .map(|(pin, level)| Output::new(pin, level, Speed::Low));
    let oled = wiring::enable_display(prepared_display);

    const HOST: usize = wiring::HOST_BUFFER;
    const PM_TX: usize = 64;
    let (mi_tx, mi_rx) =
        cortex_m::singleton!(: ([u8;HOST],[u8;HOST]) = ([0;HOST],[0;HOST])).unwrap();
    let (pm_tx, pm_rx) =
        cortex_m::singleton!(: ([u8;PM_TX],[u8;128]) = ([0;PM_TX],[0;128])).unwrap();
    let host_config = serial_config(&p.miio);
    let pm_config = serial_config(&p.pm);
    let miio = Serial::new(
        p.miio,
        p.miio_rx,
        p.miio_tx,
        mi_tx,
        mi_rx,
        UartIrqs,
        host_config,
    )
    .unwrap();
    let pm = Serial::new(p.pm, p.pm_rx, p.pm_tx, pm_tx, pm_rx, UartIrqs, pm_config).unwrap();
    #[cfg(feature = "wiring-za1")]
    let gestures = {
        let (gtx, grx) = cortex_m::singleton!(: ([u8;8],[u8;64]) = ([0;8],[0;64])).unwrap();
        let gestures_config = serial_config(&p.gestures);
        Serial::new(
            p.gestures,
            p.gestures_rx,
            p.gestures_tx,
            gtx,
            grx,
            UartIrqs,
            gestures_config,
        )
        .unwrap()
    };

    #[cfg(not(stm32f4))]
    crate::drivers::io::retime();
    #[cfg(any(feature = "wiring-meb1", not(stm32f4)))]
    crate::drivers::io::finish_pins(oled.is_some());
    let first_i2c = first_i2c.map(|(instance, bus)| (instance, bus.activate()));
    let motor = Some(Motor {
        fan,
        previous_pulses: 0,
        deadline: crate::drivers::supervisor_timer::SupervisorTimer::new(p.deadline),
        #[cfg(any(
            feature = "wiring-meb1",
            feature = "wiring-mb5",
            feature = "wiring-ac-m15-sc-b01"
        ))]
        rail,
        #[cfg(feature = "wiring-meb1")]
        release,
        #[cfg(feature = "wiring-meb1")]
        supply: Default::default(),
        _tach: tach,
        contact,
        lid,
    });

    #[cfg(not(fixed_buzzer_gate))]
    buzzer::init();
    let (pm_tx, pm_rx) = pm.split();
    Ports {
        motor,
        oled,
        rfid_rst,
        miio: Some(miio),
        pm_rx: Some(pm_rx),
        pm_tx: Some(pm_tx),
        sensor,

        speaker: Speaker {
            #[cfg(feature = "wiring-ac-m15-sc-b01")]
            enable: buzzer_enable,
            #[cfg(fixed_buzzer_gate)]
            gate: buzzer::Buzzer::new(p.buzzer_timer, p.buzzer),
        },
        i2c: [
            first_i2c,
            second_i2c.map(|(instance, bus)| (instance, bus.activate())),
        ],
        _reserved: p.reserved,
        #[cfg(feature = "wiring-ac-m6-b01")]
        keys: Some(KeyInputs {
            touch_irq: TouchInput(key),
            button: embassy_stm32::gpio::Input::new(p.rear_button, embassy_stm32::gpio::Pull::None),
        }),
        #[cfg(feature = "wiring-meb1")]
        keys: Some(KeyInputs {
            key,
            other_keys: [None, None],
        }),
        #[cfg(any(feature = "wiring-mb5", feature = "wiring-ac-m15-sc-b01"))]
        keys: Some(KeyInputs {
            key,
            other_keys: [Some(key2), Some(key3)],
        }),
        #[cfg(feature = "wiring-za1")]
        keys: Some(KeyInputs {
            key,
            other_keys: [Some(key2), None],
            gestures,
        }),
        #[cfg(feature = "wiring-ac-m6-b01")]
        _idle_high: idle_high,
        light: lights::Light::new(
            #[cfg(feature = "wiring-ac-m6-b01")]
            lights::Channels {
                _timers: (p.red_timer, p.green_timer, p.orange_timer),
                _pins: (p.green, p.orange, p.red),
            },
        ),
    }
}
