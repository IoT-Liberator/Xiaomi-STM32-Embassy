//! Fast physical outputs and transfers of exclusive ownership.
use super::Ports;
use crate::drivers::buzzer;

impl Ports {
    /// Apply simultaneous indicator and key levels to the wired PWM channels.
    pub fn lights(&mut self, lamps: [u8; 5]) {
        self.light.show(lamps);
    }

    /// Drive the configured particle sensor control line.
    pub fn sensor(&mut self, on: bool) {
        self.sensor.set_level(on.into());
    }

    /// Transfer the single buzzer to the tone task.
    pub fn take_speaker(&mut self) -> Speaker {
        self.speaker.take().expect("speaker already claimed")
    }
}

/// A fixed PWM gate or an interrupt-driven note sequencer.
pub struct Speaker {
    #[cfg(feature = "wiring-ac-m15-sc-b01")]
    pub(crate) enable: embassy_stm32::gpio::Output<'static>,
    #[cfg(not(feature = "note-sequencer"))]
    pub(crate) gate: buzzer::Buzzer,
}

impl Speaker {
    /// A fixed pitch needs a software stop. A sequencer owns its own deadline.
    pub fn start(&mut self, notes: &'static [purifier_profiles::tone::Note]) -> bool {
        #[cfg(not(feature = "note-sequencer"))]
        {
            self.gate.set(!notes.is_empty());
            true
        }
        #[cfg(feature = "note-sequencer")]
        {
            #[cfg(feature = "wiring-ac-m15-sc-b01")]
            self.enable.set_high();
            buzzer::play(notes);
            false
        }
    }

    /// Stop immediately, including any queued timer periods.
    pub fn stop(&mut self) {
        #[cfg(not(feature = "note-sequencer"))]
        self.gate.set(false);
        #[cfg(feature = "note-sequencer")]
        critical_section::with(|_| buzzer::silence());
    }
}
