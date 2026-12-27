//! Passive pin maps for the 3C and 4 Lite. These profiles select neither an
//! MCU part nor an update image. See the [board notes](../README.md).
#![no_std]
#![forbid(unsafe_code)]

mod pins;
pub use pins::*;

/// Local controls, in the order of the two active-low inputs.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum KeyLayout {
    /// A combined power and mode key, then a brightness key.
    Combined,
    /// Separate power and mode keys with a long press to toggle lock.
    ModeWithLock,
    /// Separate power and mode keys. A mode tap wakes a dark display.
    ModeWithWake,
}

/// How the host selects Favorite speed and addresses panel functions.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Controls {
    /// Direct RPM and eight nonzero brightness levels.
    DirectRpm,
    /// Fifteen Favorite levels, two nonzero brightness levels and numeric actions.
    Indexed,
}
use Pin::{Pa, Pb, Pf};

/// Timer routing observed in the controller application.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TimerOutput {
    /// Output pad.
    pub pin: Pin,
    /// GPIO alternate function.
    pub alternate_function: u8,
    /// Peripheral number.
    pub timer: u8,
    /// Output compare channel.
    pub channel: u8,
}

/// The 3C writes MSB first. The 4 Lite adds a strobe and shifts LSB first.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PanelBus {
    /// Serial clock.
    pub clock: Pin,
    /// Serial data.
    pub data: Pin,
    /// Active-low strobe on the three-wire controller.
    pub strobe: Option<Pin>,
}

/// Observed I²C2 route with fixed-function pins. The simulated sensor answers
/// SHT4x commands at address 0x44.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ClimateBus {
    /// Serial clock.
    pub scl: Pin,
    /// Serial data.
    pub sda: Pin,
    /// Seven-bit peripheral address.
    pub address: u8,
}

/// Pin assignments from register setup and interaction with the simulated board.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BoardProfile {
    /// Behaviour of short and long presses.
    pub key_layout: KeyLayout,
    /// Protocol and speed table.
    pub controls: Controls,
    /// Delay from controller startup to the identity exchange, in milliseconds.
    pub announce_ms: u64,
    /// Delay after a normal radio reply before the next command poll.
    pub poll_ms: u64,
    /// Delay from a power request to its on-state radio notification, in milliseconds.
    pub power_on_report_ms: u64,
    /// Ask the radio for its region before the first network check.
    pub request_country: bool,
    /// Duration of the startup PM placeholder in unsolicited reports.
    pub report_warmup_ms: u64,
    /// Identity expected by the radio.
    pub radio_id: &'static str,
    /// BLE product and protocol version in the reference dialogue.
    pub ble: (u16, u16),
    /// Output observed high with a running particle sensor.
    pub particle_enable: Option<Pin>,
    /// Output observed low on the two 3C revisions. Electrical role unconfirmed.
    pub held_low: Option<Pin>,
    /// MCU revision exercised in simulation.
    pub stock_version: &'static str,
    /// Link to the radio module.
    pub radio_uart: UartPins,
    /// Particle measurement frames.
    pub pms_uart: UartPins,
    /// EEPROM with 16-bit addressing.
    pub eeprom: I2cBus,
    /// Separate bus for ambient temperature and relative humidity.
    pub climate: Option<ClimateBus>,
    /// Segmented display link.
    pub panel: PanelBus,
    /// Active-low primary and secondary keys, in application order.
    pub keys: [Pin; 2],
    /// Filter compartment contact, high when open.
    pub door: Pin,
    /// Fan feedback, counted on rising edges.
    pub fg: Pin,
    /// Observed fan command timer.
    pub fan_clock: TimerOutput,
    /// Observed buzzer timer.
    pub buzzer: TimerOutput,
    /// Holding this input high avoided the factory test at startup.
    pub normal_boot_high: Option<Pin>,
}

const SERIAL_A: UartPins = UartPins {
    instance: 2,
    tx: Pa(2),
    rx: Pa(3),
    alternate_function: 1,
    baud: 9600,
};

/// First 3C. PB14 serves as power and mode, PB13 controls brightness.
pub const MB4: BoardProfile = BoardProfile {
    key_layout: KeyLayout::Combined,
    controls: Controls::DirectRpm,
    announce_ms: 2270,
    poll_ms: 140,
    power_on_report_ms: 100,
    request_country: false,
    report_warmup_ms: 22_120,
    radio_id: "zhimi.airpurifier.mb4",
    ble: (2819, 1234),
    particle_enable: Some(Pa(8)),
    held_low: Some(Pb(2)),
    stock_version: "0006",
    radio_uart: UartPins {
        instance: 1,
        tx: Pb(6),
        rx: Pb(7),
        alternate_function: 0,
        baud: 115_200,
    },
    pms_uart: SERIAL_A,
    eeprom: I2cBus {
        scl: Pb(10),
        sda: Pb(11),
        peripheral: Some((2, 1)),
        addresses: &[0x50],
    },
    climate: None,
    panel: PanelBus {
        clock: Pb(8),
        data: Pb(9),
        strobe: None,
    },
    keys: [Pb(14), Pb(13)],
    door: Pb(12),
    fg: Pa(5),
    fan_clock: TimerOutput {
        pin: Pb(0),
        alternate_function: 1,
        timer: 3,
        channel: 3,
    },
    buzzer: TimerOutput {
        pin: Pa(7),
        alternate_function: 4,
        timer: 14,
        channel: 1,
    },
    normal_boot_high: None,
};

/// Later 3C. PB13 toggles power, PB14 selects mode and controls the lock.
pub const MB4A: BoardProfile = BoardProfile {
    key_layout: KeyLayout::ModeWithLock,
    announce_ms: 2290,
    poll_ms: 180,
    power_on_report_ms: 140,
    request_country: true,
    report_warmup_ms: 12_220,
    radio_id: "zhimi.airp.mb4a",
    ble: (4692, 1234),
    stock_version: "0012",
    keys: [Pb(13), Pb(14)],
    ..MB4
};

/// 4 Lite with a separate climate sensor, a three-wire panel and reversed UART roles.
pub const RMB1: BoardProfile = BoardProfile {
    key_layout: KeyLayout::ModeWithWake,
    controls: Controls::Indexed,
    announce_ms: 2290,
    poll_ms: 200,
    power_on_report_ms: 500,
    request_country: true,
    report_warmup_ms: 0,
    radio_id: "zhimi.airp.rmb1",
    ble: (5251, 58),
    particle_enable: None,
    held_low: None,
    stock_version: "0058",
    radio_uart: UartPins {
        baud: 115_200,
        ..SERIAL_A
    },
    pms_uart: UartPins {
        instance: 1,
        tx: Pa(9),
        rx: Pa(10),
        alternate_function: 1,
        baud: 9600,
    },
    eeprom: I2cBus {
        scl: Pb(8),
        sda: Pb(9),
        peripheral: Some((1, 1)),
        addresses: &[0x50],
    },
    climate: Some(ClimateBus {
        scl: Pf(6),
        sda: Pf(7),
        address: 0x44,
    }),
    panel: PanelBus {
        clock: Pb(7),
        data: Pb(11),
        strobe: Some(Pb(10)),
    },
    keys: [Pb(14), Pb(15)],
    door: Pb(4),
    fg: Pa(6),
    fan_clock: TimerOutput {
        pin: Pa(4),
        alternate_function: 4,
        timer: 14,
        channel: 1,
    },
    buzzer: TimerOutput {
        pin: Pb(1),
        alternate_function: 1,
        timer: 3,
        channel: 4,
    },
    normal_boot_high: Some(Pa(11)),
};
