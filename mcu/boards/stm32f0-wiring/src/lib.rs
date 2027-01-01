//! Passive wiring types for the STM32F0 (Arm Cortex-M0) board profiles.
//! Purifier, fan and humidifier boards select their own routes and peripherals.
//! The application base describes the observed images and does not qualify a loader.
#![no_std]
#![forbid(unsafe_code)]

use bus_config::Oscillator;
pub use bus_config::{Clocks, Uart as UartTiming, Watchdog};
pub use processors::resources::{i2c_instance, timer_instance, uart_instance};

/// Bytes owned by the circular DMA receiver on the radio UART.
pub const RADIO_DMA_BYTES: u32 = 32;

/// Vector base in the observed stock images. The loader region is absent.
pub const STOCK_APPLICATION_BASE: u32 = 0x0800_2000;

/// An STM32 GPIO port and index.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Pin {
    /// Port A.
    Pa(u8),
    /// Port B.
    Pb(u8),
    /// Port C.
    Pc(u8),
    /// Port F.
    Pf(u8),
}

impl Pin {
    /// Decode the same schematic pin tokens as the typed HAL bindings.
    pub const fn named(name: &str) -> Self {
        match processors::resources::gpio(name) {
            (0, n) => Self::Pa(n),
            (1, n) => Self::Pb(n),
            (2, n) => Self::Pc(n),
            (5, n) => Self::Pf(n),
            _ => panic!("unsupported STM32F0 GPIO port"),
        }
    }

    /// GPIO port index and pad used by both the resolver and register adapter.
    pub const fn port_pad(self) -> (u8, u8) {
        match self {
            Self::Pa(pad) => (0, pad),
            Self::Pb(pad) => (1, pad),
            Self::Pc(pad) => (2, pad),
            Self::Pf(pad) => (5, pad),
        }
    }
}

/// Observed UART pinmux and bit rate. The profiled UARTs use 8N1 framing.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct UartPins {
    /// USART peripheral number.
    pub instance: u8,
    /// MCU transmit pin.
    pub tx: Pin,
    /// MCU receive pin.
    pub rx: Pin,
    /// Alternate function common to both pins.
    pub alternate_function: u8,
    /// Configured bits per second.
    pub baud: u32,
}

impl UartPins {
    /// Derive the common TX and RX mux from the STM32F030C8 pin metadata.
    pub const fn on(instance: u8, tx: Pin, rx: Pin, baud: u32) -> Self {
        use Pin::{Pa, Pb};
        let alternate_function = match (instance, tx, rx) {
            (1, Pb(6), Pb(7)) => 0,
            (1, Pa(9), Pa(10)) | (2, Pa(2 | 14), Pa(3 | 15)) => 1,
            _ => panic!("USART TX/RX pins do not match the selected controller and mux"),
        };
        Self {
            instance,
            tx,
            rx,
            alternate_function,
            baud,
        }
    }

    /// Validate a mux explicitly supplied by a register probe.
    pub const fn checked(self) -> Self {
        let resolved = Self::on(self.instance, self.tx, self.rx, self.baud);
        assert!(
            self.alternate_function == resolved.alternate_function,
            "USART TX/RX pins do not match the selected controller and mux"
        );
        self
    }
}

/// A role established by the observed transactions on a characterization bus.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum I2cRole {
    /// EEPROM transactions. Part identity is unconfirmed.
    Eeprom,
    /// SHT3x-compatible probe. Presence and part identity are unconfirmed.
    Sht3xProbe,
    /// HDC-family probe. Presence and part identity are unconfirmed.
    HdcProbe,
    /// Display interface. Controller identity is unconfirmed.
    Display,
    /// Transactions with an unidentified target.
    Unidentified,
}

impl I2cRole {
    /// Description of what the observed address establishes.
    pub const fn description(self) -> &'static str {
        match self {
            Self::Eeprom => "EEPROM",
            Self::Sht3xProbe => "SHT3x-compatible probe",
            Self::HdcProbe => "HDC-family probe",
            Self::Display => "display interface (controller unconfirmed)",
            Self::Unidentified => "unidentified target",
        }
    }

    /// Bind an observed role to the seven-bit address on this bus.
    pub const fn at(self, address: u8) -> I2cTarget {
        assert!(address < 128, "I2C address must be seven bits");
        I2cTarget {
            address,
            role: self,
        }
    }
}

/// One observed target, including addresses only reached by discovery probes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct I2cTarget {
    address: u8,
    /// Role supported by the observed transactions.
    pub role: I2cRole,
}

impl I2cTarget {
    /// Seven-bit transaction address.
    pub const fn address(self) -> u8 {
        self.address
    }
}

/// I²C bus observation. An address or probe does not establish a fitted part.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct I2cBus {
    /// Clock pin.
    pub scl: Pin,
    /// Data pin.
    pub sda: Pin,
    /// Peripheral number and alternate function for hardware I²C.
    pub peripheral: Option<(u8, u8)>,
    /// Targets observed in transactions or probes.
    pub targets: &'static [I2cTarget],
}

/// GPIO mux used by the board's hardware I²C route.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum I2cPinMux {
    /// Program the same alternate function on SCL and SDA.
    Alternate(u8),
    /// Preserve the board's observed fixed routing without writing AFR.
    Fixed,
}

impl I2cPinMux {
    /// Select the physical route, including the fixed I²C2 pads without AFR.
    pub const fn resolve(instance: u8, scl: Pin, sda: Pin) -> Self {
        if Self::fixed(instance, scl, sda) {
            Self::Fixed
        } else {
            Self::alternate(instance, scl, sda)
        }
    }

    const fn fixed(instance: u8, scl: Pin, sda: Pin) -> bool {
        matches!((instance, scl, sda), (2, Pin::Pf(6), Pin::Pf(7)))
    }

    /// Programmable route for these pads on the selected I²C controller.
    pub const fn alternate(instance: u8, scl: Pin, sda: Pin) -> Self {
        let Some(af) = i2c_alternate(instance, scl, sda) else {
            panic!("I2C pins do not match the selected controller and mux");
        };
        Self::Alternate(af)
    }
}

/// SCL and SDA multiplexers supported by the STM32F030C8 register model.
/// Each signal can use either of its controller's legal pads.
const fn i2c_alternate(instance: u8, scl: Pin, sda: Pin) -> Option<u8> {
    use Pin::Pb;
    match (instance, scl, sda) {
        (1, Pb(6 | 8), Pb(7 | 9)) | (2, Pb(10), Pb(11)) => Some(1),
        _ => None,
    }
}

const fn check_i2c_pins(instance: u8, scl: Pin, sda: Pin, pin_mux: I2cPinMux) {
    match pin_mux {
        I2cPinMux::Fixed => assert!(
            I2cPinMux::fixed(instance, scl, sda),
            "fixed STM32F030 route requires I2C2 on PF6/PF7"
        ),
        I2cPinMux::Alternate(af) => assert!(
            matches!(i2c_alternate(instance, scl, sda), Some(route) if route == af),
            "I2C pins do not match the selected controller and mux"
        ),
    }
}

impl I2cBus {
    /// Validate the observed addresses and hardware mux where present.
    pub const fn checked(self) -> Self {
        if let Some((instance, af)) = self.peripheral {
            check_i2c_pins(instance, self.scl, self.sda, I2cPinMux::Alternate(af));
        }
        let mut i = 0;
        while i < self.targets.len() {
            let mut j = 0;
            while j < i {
                assert!(
                    self.targets[j].address != self.targets[i].address,
                    "two I2C targets use the same address"
                );
                j += 1;
            }
            i += 1;
        }
        self
    }

    /// Addresses for one role, in the board's declared probe order.
    pub fn addresses_for(self, role: I2cRole) -> impl Iterator<Item = u8> {
        self.targets
            .iter()
            .filter(move |target| target.role == role)
            .map(|target| target.address)
    }
}

/// Register selection and Standard-mode timing derived from an I²C route.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct I2cSetup {
    /// Peripheral register base address.
    pub base: u32,
    /// Bit to enable the peripheral on APB1.
    pub enable: u32,
    /// Whether the I²C kernel clock requires selecting SYSCLK.
    pub select_sysclk: bool,
    /// SCL and SDA in bus order.
    pub pins: [Pin; 2],
    /// GPIO routing for both pins.
    pub pin_mux: I2cPinMux,
    /// TIMINGR value for Standard-mode operation.
    pub timing: u32,
}

impl I2cSetup {
    /// Resolve register selection, GPIO mode and timing for a hardware route.
    pub const fn resolve(
        clocks: Clocks,
        instance: u8,
        scl: Pin,
        sda: Pin,
        pin_mux: I2cPinMux,
    ) -> Self {
        check_i2c_pins(instance, scl, sda, pin_mux);
        let (base, enable, select_sysclk) = match instance {
            1 => (0x4000_5400, 1 << 21, true),
            2 => (0x4000_5800, 1 << 22, false),
            _ => panic!("STM32F030 I2C instance has no configured registers"),
        };
        Self {
            base,
            enable,
            select_sysclk,
            pins: [scl, sda],
            pin_mux,
            timing: standard_i2c_timing(clocks, instance),
        }
    }
}

/// Resolve an internal-oscillator clock plan for the STM32F030 build model.
pub const fn internal_clock(system_hz: u32) -> Clocks {
    processors::stm32f030::STM32F030C8
        .clocks
        .resolve(Oscillator::Internal, system_hz)
}

/// Watchdog configuration available before board selection or PLL startup.
pub const fn independent_watchdog(ms: u32) -> Watchdog {
    Watchdog::resolve(processors::stm32f030::STM32F030C8.clocks.low_speed(), ms)
}

/// PLLMUL with HSI/2 as input and no AHB or APB division.
pub const fn pll_register(clocks: Clocks) -> u32 {
    assert!(
        matches!(clocks.oscillator, Oscillator::Internal)
            && clocks.pll.prediv == 2
            && clocks.pll.mul >= 2
            && clocks.pll.mul <= 12
            && clocks.pll.div == 1
            && clocks.sys == clocks.pll.mul * 4_000_000
            && clocks.apb1 == clocks.sys
            && clocks.apb2 == clocks.sys
            && clocks.timer == clocks.sys,
        "STM32F030 requires the undivided HSI/2 PLL clock plan"
    );
    (clocks.pll.mul - 2) << 18
}

/// Flash prefetch and wait-state selection before switching to the PLL.
pub const fn flash_access_register(clocks: Clocks) -> u32 {
    (1 << 4) | ((clocks.sys > 24_000_000) as u32)
}

/// I2C1 selects SYSCLK. I2C2 uses APB1.
pub const fn standard_i2c_timing(clocks: Clocks, instance: u8) -> u32 {
    let hz = match instance {
        1 => clocks.sys,
        2 => clocks.apb1,
        _ => panic!("STM32F030 I2C instance has no configured clock domain"),
    };
    bus_config::standard_timingr(hz)
}

/// Both links use the respective APB domain with 16× oversampling.
pub const fn uart_timing(clocks: Clocks, pins: UartPins) -> UartTiming {
    let hz = match pins.checked().instance {
        1 => clocks.apb2,
        2 => clocks.apb1,
        _ => panic!("STM32F030 UART instance has no configured clock domain"),
    };
    UartTiming::resolve(hz, pins.baud)
}
