//! Xiaomi 4 Lite (rmb1) routing observed with stock MCU application 0058.

use purifier_profiles::segmented;
use purifier_profiles::storage::{FilterRecord, PreferenceMap, SparseLayout};

use super::profile::{
    BoardProfile, ClimateBus, I2cBus, KeyLayout, PanelBus,
    Pin::{Pa, Pb, Pf},
    TimerOutput, USART2_PA2_PA3, UartPins,
};

/// 4 Lite with a separate climate sensor, a three-wire panel and reversed UART roles.
pub const RMB1: BoardProfile = BoardProfile {
    key_layout: KeyLayout::ModeWithWake,
    speeds: &purifier_profiles::RMB1,
    motor_limits: &purifier_profiles::motor::RMB1_LIMITS,
    pulses_per_rev: 15,
    protocol: &segmented::RMB1,
    particle_enable: None,
    held_low: None,
    radio_uart: UartPins {
        baud: 115_200,
        ..USART2_PA2_PA3
    },
    pms_uart: UartPins {
        instance: 1,
        tx: Pa(9),
        rx: Pa(10),
        alternate_function: 1,
        baud: 9600,
    },
    storage: SparseLayout {
        preferences: PreferenceMap::ByteCells,
        filter: FilterRecord::Seconds,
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
