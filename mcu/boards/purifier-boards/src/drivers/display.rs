//! Choose the controller by the hardware in the pin map. Each driver owns
//! the SPI bus and the last successful brightness. A concrete driver type
//! keeps unused DMA futures and command sequences out of the flash image.
//! For the bus rate follow clocks/timing.rs (divider) to drivers/io.rs
//! The board binding applies the divider to the selected SPI kernel clock.
#[cfg(any(
    full_catalogue,
    any(
        feature = "wiring-meb1",
        feature = "wiring-mb5",
        feature = "wiring-ac-m15-sc-b01"
    )
))]
use display_core::{Brightness, Framebuffer, Window};
use display_core::{Interface, Panel};
#[cfg(any(full_catalogue, feature = "wiring-za1"))]
use drv_ssd1320::Ssd1320;
#[cfg(any(
    full_catalogue,
    any(
        feature = "wiring-ac-m6-b01",
        feature = "wiring-meb1",
        feature = "wiring-mb5",
        feature = "wiring-ac-m15-sc-b01"
    )
))]
use drv_ssd1327::Ssd1327;
#[cfg(any(
    full_catalogue,
    any(
        feature = "wiring-meb1",
        feature = "wiring-mb5",
        feature = "wiring-ac-m15-sc-b01"
    )
))]
use drv_ssd1327::Variant;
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

#[cfg(any(full_catalogue, feature = "wiring-ac-m6-b01"))]
impl DisplayWiring for OledPanel<{ Hardware::AcM6B01 as u8 }> {
    const RESET_MS: (u64, u64) = (1, 10);
    type Driver<I: Interface> = Ssd1327<I>;
    fn attach<I: Interface>(bus: I) -> Self::Driver<I> {
        Ssd1327::new(bus)
    }
}

#[cfg(any(full_catalogue, feature = "wiring-za1"))]
impl DisplayWiring for OledPanel<{ Hardware::Za1Board as u8 }> {
    const RESET_MS: (u64, u64) = (10, 20);
    type Driver<I: Interface> = Ssd1320<I>;
    fn attach<I: Interface>(bus: I) -> Self::Driver<I> {
        Ssd1320::new(bus)
    }
}

#[cfg(any(
    full_catalogue,
    any(
        feature = "wiring-meb1",
        feature = "wiring-mb5",
        feature = "wiring-ac-m15-sc-b01"
    )
))]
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

#[cfg(any(full_catalogue, feature = "wiring-meb1"))]
timed!(Meb1Board, Elite);
#[cfg(any(full_catalogue, feature = "wiring-mb5"))]
timed!(Mb5Board, Fourth);
#[cfg(any(full_catalogue, feature = "wiring-ac-m15-sc-b01"))]
timed!(AcM15ScB01, Fourth);

/// Timed initialization with the brightness sequence of the selected panel.
#[cfg(any(
    full_catalogue,
    any(
        feature = "wiring-meb1",
        feature = "wiring-mb5",
        feature = "wiring-ac-m15-sc-b01"
    )
))]
pub struct TimedSsd1327<I> {
    bus: I,
    variant: Variant,
    brightness: Option<Brightness>,
}

#[cfg(any(
    full_catalogue,
    any(
        feature = "wiring-meb1",
        feature = "wiring-mb5",
        feature = "wiring-ac-m15-sc-b01"
    )
))]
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
        type Selected = OledPanel<
            {
                crate::board::ACTIVE_TARGET
                    .hal_binding()
                    .expect("missing OLED board") as u8
            },
        >;
        let (low, settle) = Selected::RESET_MS;
        self.reset.set_low();
        embassy_time::Timer::after_millis(low).await;
        self.reset.set_high();
        embassy_time::Timer::after_millis(settle).await;
        Selected::attach(self)
    }
}
