// Adapted from IoT-Liberator/CortexSim 72932f29. See CortexSim-LICENSE and CortexSim-NOTICE.
//! Attach pixel controllers to SPI or segment panels to GPIO.
use super::*;

/// The display of a board.
#[derive(Clone)]
pub enum Display {
    None,
    Ssd1327(Rc<RefCell<Ssd1327>>),
    Ssd1320(Rc<RefCell<Ssd1320>>),
    Digits(Rc<RefCell<LedDigits>>),
}

impl Display {
    /// (data bytes, unknown commands, bytes ignored while deselected).
    pub fn counts(&self) -> (u64, u64, u64) {
        match self {
            Display::Ssd1327(d) => {
                let d = d.borrow();
                (d.data_bytes, d.unknown_commands, d.ignored_bytes)
            }
            Display::Ssd1320(d) => {
                let d = d.borrow();
                (d.data_bytes, d.unknown_commands, d.ignored_bytes)
            }
            Display::None => (0, 0, 0),
            Display::Digits(d) => {
                let d = d.borrow();
                (d.data_bytes, d.unknown_commands, d.ignored_bytes)
            }
        }
    }
    pub fn on(&self) -> bool {
        match self {
            Display::Ssd1327(d) => d.borrow().on,
            Display::Ssd1320(d) => d.borrow().on,
            Display::Digits(d) => d.borrow().on,
            Display::None => false,
        }
    }
    /// What is in the display RAM: a 128x96 picture in 8-bit gray, or the
    /// segments of the digits.
    pub fn frame(&self) -> Vec<u8> {
        match self {
            Display::Ssd1327(d) => d.borrow().ram_frame(96),
            Display::Ssd1320(d) => d.borrow().ram_frame(16, 64, 96),
            Display::Digits(d) => d.borrow().ram.to_vec(),
            Display::None => Vec::new(),
        }
    }
}

impl Display {
    pub(super) fn attach(p: &Product, sys: &System) -> Result<Self, String> {
        let hub = &sys.p.f4;
        let display = match p.panel {
            Panel::None => Display::None,
            Panel::Ssd1327 { dc, reset } => {
                let bus = p
                    .oled_bus
                    .ok_or("OLED controller missing its SPI connection")?;
                let d = Rc::new(RefCell::new(Ssd1327::new(bus.cs, dc, reset)));
                hub.spi_devs.borrow_mut()[bus.instance] = Some(d.clone());
                Display::Ssd1327(d)
            }
            Panel::Ssd1320 { dc, reset } => {
                let bus = p
                    .oled_bus
                    .ok_or("OLED controller missing its SPI connection")?;
                let d = Rc::new(RefCell::new(Ssd1320::new(bus.cs, dc, reset)));
                hub.spi_devs.borrow_mut()[bus.instance] = Some(d.clone());
                Display::Ssd1320(d)
            }
            Panel::Digits(wires) => Display::Digits(Rc::new(RefCell::new(LedDigits::new(wires)))),
        };

        Ok(display)
    }
}
