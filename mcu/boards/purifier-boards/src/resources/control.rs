//! Fast physical outputs and transfers of exclusive ownership.
use super::Ports;
use crate::drivers::buzzer;
#[cfg(feature = "polled-io")]
use {crate::drivers::contacts::EVENTS, embassy_stm32::gpio::Input};

impl Ports {
    /// Apply simultaneous indicator and key levels to the wired PWM channels.
    pub fn lights(&mut self, lamps: [u8; 5]) {
        #[cfg(feature = "mb3")]
        self.aqi_leds.show([lamps[0], lamps[1], lamps[2]]);
        #[cfg(feature = "polled-io")]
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
    #[cfg(feature = "vb4")]
    pub(crate) enable: embassy_stm32::gpio::Output<'static>,
    #[cfg(feature = "mb3")]
    pub(crate) gate: buzzer::Buzzer,
}

impl Speaker {
    /// A fixed pitch needs a software stop. A sequencer owns its own deadline.
    pub fn start(&mut self, notes: &'static [purifier_profiles::tone::Note]) -> bool {
        #[cfg(feature = "mb3")]
        {
            self.gate.set(!notes.is_empty());
            true
        }
        #[cfg(feature = "polled-io")]
        {
            #[cfg(feature = "vb4")]
            self.enable.set_high();
            buzzer::play(notes);
            false
        }
    }

    /// Stop immediately, including any queued timer periods.
    pub fn stop(&mut self) {
        #[cfg(feature = "mb3")]
        self.gate.set(false);
        #[cfg(feature = "polled-io")]
        critical_section::with(|_| buzzer::silence());
    }
}

#[cfg(feature = "polled-io")]
impl super::KeyInputs {
    /// Take one byte from the gesture receiver.
    #[cfg(feature = "za1")]
    pub fn gesture_read(&mut self) -> Option<u8> {
        crate::drivers::io::byte(&mut self.gestures)
    }

    /// On Elite bit zero is the active-low interrupt of the touch controller.
    pub fn sample(&self) -> super::KeySample {
        let mask = EVENTS.keys([
            self.key.is_high() == cfg!(feature = "za1"),
            self.other_keys[0].as_ref().is_some_and(Input::is_low),
            self.other_keys[1].as_ref().is_some_and(Input::is_low),
        ]);
        if cfg!(feature = "meb1") {
            super::KeySample::TouchInterrupt(mask & 1 != 0)
        } else {
            super::KeySample::Buttons(mask)
        }
    }
}
