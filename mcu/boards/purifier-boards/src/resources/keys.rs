//! The pin map exports its reader as KeyInputs. Each reader moves its
//! peripherals to the sampling tasks once. The UI shares one ordered queue.
use crate::KeyLine;
use crate::board::wiring::KEY_LINE;
pub use crate::drivers::contacts::TouchInput;
use crate::drivers::contacts::{EVENTS, Line};
#[cfg(wired = "gestures_tx")]
use crate::drivers::io::Serial;
use embassy_stm32::gpio::Input;

/// Debounce and hold times of the rear button.
pub const BUTTON: purifier_core::button::ButtonConfig = purifier_core::button::ButtonConfig {
    debounce_ms: 30,
    long_press_ms: 1500,
};
/// Button sampling period in milliseconds.
pub const BUTTON_POLL_MS: u64 = 10;
/// The rear button pulls its line low. Inferred, not measured.
pub const BUTTON_ACTIVE_LOW: bool = KeyLine::AUXILIARY_GPIO.asserted(false);
/// Touch controller status register; bit 0 set while the key is touched.
pub const TOUCH_STATUS_REG: u8 = 0x15;
/// Touch status poll period while the key is held, in milliseconds.
pub const TOUCH_POLL_MS: u64 = 50;
/// Touch qualification: a held key is a long press after two seconds (stock: power).
pub const TOUCH: purifier_core::button::ButtonConfig = purifier_core::button::ButtonConfig {
    debounce_ms: 0,
    long_press_ms: 2_000,
};

/// The application supplies the executor and the queue. Wiring determines
/// which readers run. The application shares the declared controllers.
pub trait KeyTasks {
    /// Start the rear button sampler on its own GPIO.
    fn button(&self, pin: Input<'static>);
    /// Start the task that rearms the touch controller interrupt.
    fn touch(&self, irq: TouchInput);
    /// Sample lines, the optional shared-bus controller and gesture UART.
    fn scan(&self, input: Scanned);
}

/// The interrupt belongs to a dedicated controller. The rear key remains
/// responsive even while that controller is being recovered.
pub struct DedicatedTouch {
    pub(crate) touch_irq: TouchInput,
    pub(crate) button: Input<'static>,
}

impl DedicatedTouch {
    /// Spawn both readers without blocking the button on a touch read.
    pub fn start(self, tasks: impl KeyTasks) {
        tasks.button(self.button);
        tasks.touch(self.touch_irq);
    }
}

/// GPIO and shared-bus scanning share the same 5 ms sample clock.
pub struct Scanned {
    pub(crate) key: Line,
    pub(crate) other_keys: [Option<Input<'static>>; 2],
    #[cfg(wired = "gestures_tx")]
    pub(crate) gestures: Serial,
}

/// Meaning of the sampled lines on a scanned panel.
pub enum KeySample {
    /// Active buttons in product ID order.
    Buttons(u8),
    /// A register read on the shared climate bus supplies the touch mask.
    TouchInterrupt(bool),
}

impl Scanned {
    /// Start a single sampler for these physical lines.
    pub fn start(self, tasks: impl KeyTasks) {
        tasks.scan(self);
    }

    /// Take one pending byte if the wiring includes a gesture UART.
    pub fn gesture_read(&mut self) -> Option<u8> {
        #[cfg(wired = "gestures_tx")]
        return crate::drivers::io::byte(&mut self.gestures);
        #[cfg(not(wired = "gestures_tx"))]
        None
    }

    /// Preserve a short primary-key pulse until sampled.
    pub fn sample(&self) -> KeySample {
        let mask = EVENTS.keys([
            KEY_LINE.asserted(self.key.is_high()),
            self.other_keys[0]
                .as_ref()
                .is_some_and(|pin| KeyLine::AUXILIARY_GPIO.asserted(pin.is_high())),
            self.other_keys[1]
                .as_ref()
                .is_some_and(|pin| KeyLine::AUXILIARY_GPIO.asserted(pin.is_high())),
        ]);
        if matches!(KEY_LINE, KeyLine::SharedFalling) {
            KeySample::TouchInterrupt(mask & 1 != 0)
        } else {
            KeySample::Buttons(mask)
        }
    }
}
