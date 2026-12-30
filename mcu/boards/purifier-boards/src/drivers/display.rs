//! Choose the controller by the hardware in the pin map. Each driver owns
//! the SPI bus and the last successful brightness. A concrete driver type
//! keeps unused DMA futures and command sequences out of the flash image.
use display_core::{Brightness, Framebuffer, Interface, Panel, Window};
use drv_ssd1320::Ssd1320;
use drv_ssd1327::{Ssd1327, Variant};
use purifier_profiles::Hardware;

/// The generic argument is the discriminant of a [Hardware] value.
pub struct OledPanel<const BOARD: u8>;

/// Binding from a board to the driver of its physical display.
pub trait DisplayWiring {
    /// Time held low, then time from release to the first command, in milliseconds.
    const RESET_MS: (u64, u64);
    /// The one command set used on this bus.
    type Driver<I: Interface>: Panel<Error = I::Error>;
    /// Attach the transport after reset.
    fn attach<I: Interface>(bus: I) -> Self::Driver<I>;
}

impl DisplayWiring for OledPanel<{ Hardware::Mb3 as u8 }> {
    const RESET_MS: (u64, u64) = (1, 10);
    type Driver<I: Interface> = Ssd1327<I>;
    fn attach<I: Interface>(bus: I) -> Self::Driver<I> {
        Ssd1327::new(bus)
    }
}

impl DisplayWiring for OledPanel<{ Hardware::Za1 as u8 }> {
    const RESET_MS: (u64, u64) = (10, 20);
    type Driver<I: Interface> = Ssd1320<I>;
    fn attach<I: Interface>(bus: I) -> Self::Driver<I> {
        Ssd1320::new(bus)
    }
}

macro_rules! timed {
    ($board:ident, $variant:ident) => {
        impl DisplayWiring for OledPanel<{ Hardware::$board as u8 }> {
            const RESET_MS: (u64, u64) = (10, 20);
            type Driver<I: Interface> = TimedSsd1327<I>;
            fn attach<I: Interface>(bus: I) -> Self::Driver<I> {
                TimedSsd1327 {
                    bus,
                    variant: Variant::$variant,
                    brightness: None,
                }
            }
        }
    };
}

timed!(Meb1, Elite);
timed!(Mb5, Fourth);
timed!(Vb4, Fourth);

/// Timed initialization with the brightness sequence of the selected panel.
pub struct TimedSsd1327<I> {
    bus: I,
    variant: Variant,
    brightness: Option<Brightness>,
}

impl<I: Interface> Panel for TimedSsd1327<I> {
    type Error = I::Error;

    async fn initialize(&mut self, _: &mut Framebuffer) -> Result<(), Self::Error> {
        self.brightness = None;
        self.variant.initialize(&mut self.bus).await
    }

    async fn flush_window(&mut self, frame: &Framebuffer, area: Window) -> Result<(), Self::Error> {
        Ssd1327::new(&mut self.bus).flush_window(frame, area).await
    }

    async fn set_brightness(&mut self, level: Brightness) -> Result<(), Self::Error> {
        if self.brightness != Some(level) {
            self.brightness = None;
            self.variant.set_brightness(&mut self.bus, level).await?;
            self.brightness = Some(level);
        }
        Ok(())
    }
}

#[cfg(feature = "ports")]
impl super::Oled {
    /// The reset pin starts low. Only the display task may release the panel.
    pub async fn connect(mut self) -> impl Panel<Error = super::TransferError> {
        type Selected = OledPanel<{ crate::board::wiring::REFERENCE.hardware() as u8 }>;
        let (low, settle) = Selected::RESET_MS;
        self.reset.set_low();
        embassy_time::Timer::after_millis(low).await;
        self.reset.set_high();
        embassy_time::Timer::after_millis(settle).await;
        Selected::attach(self)
    }
}
