//! Type-level binding of the board's display sequence to one controller.
use display_core::{Brightness, Framebuffer, Interface, Panel, Window};
use drv_ssd1320::Ssd1320;
use drv_ssd1327::{Ssd1327, Variant};
use purifier_profiles::boards::display::DisplaySequence;

/// A concrete driver selected by a [DisplaySequence] discriminant.
pub struct OledPanel<const SEQUENCE: u8>;

/// Binding from an OLED initialization sequence to its controller driver.
pub trait DisplayWiring {
    /// The command set used on this bus.
    type Driver<I: Interface>: Panel<Error = I::Error>;
    /// Attach the transport after reset.
    fn attach<I: Interface>(bus: I) -> Self::Driver<I>;
}

impl DisplayWiring for OledPanel<{ DisplaySequence::Ssd1327Clear as u8 }> {
    type Driver<I: Interface> = Ssd1327<I>;
    fn attach<I: Interface>(bus: I) -> Self::Driver<I> {
        Ssd1327::new(bus)
    }
}

impl DisplayWiring for OledPanel<{ DisplaySequence::Ssd1320Clear as u8 }> {
    type Driver<I: Interface> = Ssd1320<I>;
    fn attach<I: Interface>(bus: I) -> Self::Driver<I> {
        Ssd1320::new(bus)
    }
}

const OFFSET_THEN_REMAP: u8 = DisplaySequence::Ssd1327OffsetThenRemap as u8;
const REMAP_THEN_OFFSET: u8 = DisplaySequence::Ssd1327RemapThenOffset as u8;

macro_rules! timed {
    ($sequence:ident) => {
        impl DisplayWiring for OledPanel<$sequence> {
            type Driver<I: Interface> = TimedSsd1327<I, $sequence>;
            fn attach<I: Interface>(bus: I) -> Self::Driver<I> {
                TimedSsd1327 {
                    bus,
                    brightness: None,
                }
            }
        }
    };
}

timed!(OFFSET_THEN_REMAP);
timed!(REMAP_THEN_OFFSET);

/// SSD1327 with a timed initialization sequence and cached brightness.
pub struct TimedSsd1327<I, const SEQUENCE: u8> {
    bus: I,
    brightness: Option<Brightness>,
}

impl<I, const SEQUENCE: u8> TimedSsd1327<I, SEQUENCE> {
    const VARIANT: Variant = match SEQUENCE {
        OFFSET_THEN_REMAP => Variant::OffsetThenRemap,
        REMAP_THEN_OFFSET => Variant::RemapThenOffset,
        _ => panic!("timed SSD1327 driver requires a timed SSD1327 sequence"),
    };
}

impl<I: Interface, const SEQUENCE: u8> Panel for TimedSsd1327<I, SEQUENCE> {
    type Error = I::Error;

    async fn initialize(&mut self, _: &mut Framebuffer) -> Result<(), Self::Error> {
        self.brightness = None;
        Self::VARIANT.initialize(&mut self.bus).await
    }

    async fn flush_window(&mut self, frame: &Framebuffer, area: Window) -> Result<(), Self::Error> {
        Ssd1327::new(&mut self.bus).flush_window(frame, area).await
    }

    async fn set_brightness(&mut self, level: Brightness) -> Result<(), Self::Error> {
        if self.brightness != Some(level) {
            self.brightness = None;
            Self::VARIANT.set_brightness(&mut self.bus, level).await?;
            self.brightness = Some(level);
        }
        Ok(())
    }
}

#[cfg(feature = "ports")]
mod connection {
    use super::*;
    use core::{convert::Infallible, marker::PhantomData};
    use purifier_profiles::boards::display::DisplayStartup;

    const UNPOPULATED: u8 = u8::MAX;
    const STARTUP: Option<DisplayStartup> =
        match crate::board::ACTIVE_TARGET.product().board.schematic() {
            Some(schematic) => schematic.display_startup,
            None => None,
        };
    type SelectedPanel = OledPanel<
        {
            match STARTUP {
                Some(startup) => startup.sequence as u8,
                None => UNPOPULATED,
            }
        },
    >;

    // A board without a display has no transport to pass to connect. The
    // uninhabited associated type lets the same application compile there.
    pub struct Unpopulated<E>(Infallible, PhantomData<E>);

    impl<E> Panel for Unpopulated<E> {
        type Error = E;
        async fn initialize(&mut self, _: &mut Framebuffer) -> Result<(), E> {
            match self.0 {}
        }
        async fn flush_window(&mut self, _: &Framebuffer, _: Window) -> Result<(), E> {
            match self.0 {}
        }
        async fn set_brightness(&mut self, _: Brightness) -> Result<(), E> {
            match self.0 {}
        }
    }

    impl DisplayWiring for OledPanel<UNPOPULATED> {
        type Driver<I: Interface> = Unpopulated<I::Error>;
        fn attach<I: Interface>(_: I) -> Self::Driver<I> {
            unreachable!("no display transport is owned without a fitted panel")
        }
    }

    impl super::super::Oled {
        /// The reset pin starts low. Only the display task may release the panel.
        pub async fn connect(mut self) -> impl Panel<Error = super::super::TransferError> {
            let startup = STARTUP.expect("a display transport requires a fitted panel");
            let (low, settle) = startup.reset_ms;
            self.reset.set_low();
            embassy_time::Timer::after_millis(low).await;
            self.reset.set_high();
            embassy_time::Timer::after_millis(settle).await;
            SelectedPanel::attach(self)
        }
    }
}
