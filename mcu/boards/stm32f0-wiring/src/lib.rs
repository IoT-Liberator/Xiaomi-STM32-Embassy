//! Passive wiring types for the STM32F0 (Arm Cortex-M0) board profiles.
//! Purifier, fan and humidifier boards select their own routes and peripherals.
//! The application base describes the observed images and does not qualify a loader.
#![no_std]
#![forbid(unsafe_code)]

use bus_config::Oscillator;
pub use bus_config::{Clocks, Uart as UartTiming, Watchdog};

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

/// I²C bus observation. An address or probe does not establish a fitted part.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct I2cBus {
    /// Clock pin.
    pub scl: Pin,
    /// Data pin.
    pub sda: Pin,
    /// Peripheral number and alternate function for hardware I²C.
    pub peripheral: Option<(u8, u8)>,
    /// Seven-bit addresses observed in transactions or probes.
    pub addresses: &'static [u8],
}

/// GPIO mux used by the board's hardware I²C route.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum I2cPinMux {
    /// Program the same alternate function on SCL and SDA.
    Alternate(u8),
    /// Preserve the board's observed fixed routing without writing AFR.
    Fixed,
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
        match pin_mux {
            I2cPinMux::Fixed => assert!(
                matches!((instance, scl, sda), (2, Pin::Pf(6), Pin::Pf(7))),
                "fixed STM32F030 route requires I2C2 on PF6/PF7"
            ),
            I2cPinMux::Alternate(af) => {
                assert!(af < 16, "I2C alternate function exceeds GPIO width")
            }
        }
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
    let hz = match pins.instance {
        1 => clocks.apb2,
        2 => clocks.apb1,
        _ => panic!("STM32F030 UART instance has no configured clock domain"),
    };
    UartTiming::resolve(hz, pins.baud)
}
