//! Fast physical outputs and transfers of exclusive ownership.
use super::Ports;
use crate::drivers::buzzer;

impl Ports {
    /// Apply simultaneous indicator and key levels to the wired PWM channels.
    pub fn lights(&mut self, lamps: [u8; 5]) {
        self.light.show(lamps);
    }

    /// Apply the sensor level and report an actual falling edge.
    /// Repeating a level must not restart the recovery timer.
    #[must_use]
    pub fn sensor(&mut self, on: bool) -> bool {
        let falling = !on && self.sensor.is_set_high();
        self.sensor.set_level(on.into());
        falling
    }

    /// Transfer the single buzzer to the tone task.
    pub fn take_speaker(&mut self) -> Speaker {
        self.speaker.take().expect("speaker already claimed")
    }
}

/// A timer-driven speaker.
pub struct Speaker {
    #[cfg(feature = "wiring-ac-m15-sc-b01")]
    pub(crate) enable: embassy_stm32::gpio::Output<'static>,
    #[cfg(fixed_buzzer_gate)]
    pub(crate) gate: buzzer::Buzzer,
}

impl Speaker {
    /// Start notes whose duration is measured by the buzzer timer.
    pub fn start(&mut self, notes: &'static [purifier_profiles::tone::Note]) {
        #[cfg(fixed_buzzer_gate)]
        self.gate.play(notes);
        #[cfg(not(fixed_buzzer_gate))]
        {
            #[cfg(feature = "wiring-ac-m15-sc-b01")]
            self.enable.set_high();
            buzzer::play(notes);
        }
    }

    /// Stop immediately, including any queued timer periods.
    pub fn stop(&mut self) {
        critical_section::with(|_| buzzer::silence());
    }
}
