//! Xiaomi 3C (mb4) routing observed with stock MCU application 0006.

use purifier_profiles::segmented;
use purifier_profiles::storage::{FilterRecord, PreferenceMap, SparseLayout};

use super::profile::{
    BoardProfile, I2cBus, KeyLayout, PanelBus,
    Pin::{Pa, Pb},
    TimerOutput, USART2_PA2_PA3, UartPins,
};

/// First 3C. PB14 serves as power and mode, PB13 controls brightness.
pub const MB4: BoardProfile = BoardProfile {
    key_layout: KeyLayout::Combined,
    speeds: &purifier_profiles::MB4,
    motor_limits: &purifier_profiles::motor::MB4_LIMITS,
    pulses_per_rev: 15,
    protocol: &segmented::MB4,
    particle_enable: Some(Pa(8)),
    held_low: Some(Pb(2)),
    radio_uart: UartPins {
        instance: 1,
        tx: Pb(6),
        rx: Pb(7),
        alternate_function: 0,
        baud: 115_200,
    },
    pms_uart: USART2_PA2_PA3,
    storage: SparseLayout {
        preferences: PreferenceMap::CrcRecords,
        filter: FilterRecord::MinutesWithCrc,
    },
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
