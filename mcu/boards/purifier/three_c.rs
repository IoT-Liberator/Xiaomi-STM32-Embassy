//! Buses and processor shared by the two observed 3C assemblies.
use super::*;
use processors::stm32f030::STM32F030C8 as CHIP;

use crate::boards::segment_pins::{
    I2cPads::OpenDrainWithInternalPullUps,
    PanelBus,
    Pin::{Pa, Pb},
    SegmentPins, StandardI2c, TimerOutput, UartPins,
};
use crate::devices::{EEPROM, bind_i2c};

pub(super) const fn pins(keys: [crate::boards::segment_pins::Pin; 2]) -> SegmentPins {
    SegmentPins {
        held_low: Some(Pb(2)),
        radio_uart: UartPins {
            instance: 1,
            tx: Pb(6),
            rx: Pb(7),
            alternate_function: 0,
            baud: crate::devices::RADIO.baud,
        },
        pms_uart: UartPins {
            instance: 2,
            tx: Pa(2),
            rx: Pa(3),
            alternate_function: 1,
            baud: crate::devices::PARTICLES.baud,
        },
        particle_enable: Some(Pa(8)),
        // Independent polled clients need separate controllers; sharing requires arbitration.
        i2c: const {
            &[StandardI2c {
                scl: Pb(10),
                sda: Pb(11),
                instance: 2,
                pin_mux: stm32f0_wiring::I2cPinMux::Alternate(1),
                pads: OpenDrainWithInternalPullUps,
                devices: &[bind_i2c(EEPROM, 0x50)],
            }]
        },
        // GPIO display link. No hardware SPI controller drives this panel.
        panel: Some(PanelBus {
            clock: Pb(8),
            data: Pb(9),
            strobe: None,
        }),
        keys,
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
    }
}

const SYSTEM_CLOCK_HZ: u32 = 48 * MEGAHERTZ;

pub(super) const fn assembly(
    key: &'static str,
    id: &'static str,
    pins: &'static segment_pins::SegmentPins,
    buses: Buses,
) -> Board {
    Board {
        key,
        id,
        revision: Evidence::Unknown,
        marking: Evidence::Unknown,
        routing: Routing::Segment(pins),
        #[cfg(not(target_arch = "arm"))]
        host_routing: None,
        contacts: Contacts {
            door: OpenLevel::High,
            lid: None,
        },
        buzzer: Buzzer::Gate,
        stages: Stages::None,
        indicator_channels: (0, 0),
        motor_timer: pins.fan_clock.timer,
        processor: &CHIP,
        clocks: CHIP.clocks.resolve(Oscillator::Internal, SYSTEM_CLOCK_HZ),
        buses,
        reservations: Reservations::NONE.with_radio_dma().with_motor_latch(),
        reset: ResetCircuit::POWER_ON,
        gas: None,

        particle_control: ParticleControl::Fixed,
    }
}
