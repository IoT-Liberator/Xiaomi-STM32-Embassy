//! Four-wire SPI, active-low select and eight-bit words. Each driver
//! specifies its waveform and each board may impose a lower bus ceiling.
use crate::Clocks;

/// Both supported modes sample on the rising edge.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SpiMode {
    /// SCK idles low.
    Mode0,
    /// SCK idles high.
    Mode3,
}

/// Minimum intervals in ns, except the maximum transition time. Pairs are
/// setup/hold or low/high, in that order.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct SpiDevice {
    /// Driver or component name.
    pub name: &'static str,
    /// Electrical clock polarity and phase.
    pub mode: SpiMode,
    /// Minimum complete clock period.
    pub cycle_ns: u32,
    /// SCK pulse width.
    pub pulse_ns: (u32, u32),
    /// D/C relative to the transaction.
    pub address_ns: (u32, u32),
    /// CS relative to the transaction.
    pub select_ns: (u32, u32),
    /// Data relative to the sampling edge.
    pub data_ns: (u32, u32),
    /// Worst permitted rise or fall time. Check on a scope at qualification.
    pub edge_ns: u32,
}

const fn larger(pair: (u32, u32)) -> u32 {
    if pair.0 > pair.1 { pair.0 } else { pair.1 }
}

impl SpiDevice {
    /// Allow a full transition in each half cycle with symmetric SCK.
    pub const fn max_hz(self) -> u32 {
        let half = larger((larger(self.pulse_ns), larger(self.data_ns))) + self.edge_ns;
        1_000_000_000 / larger((self.cycle_ns, 2 * half))
    }
}

/// Drive strength selected for the serial clock and data pins.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SpiSlew {
    /// Medium slew.
    Medium,
    /// High slew.
    High,
    /// Very high slew.
    VeryHigh,
}

/// Processor limits at the specified load. CS and D/C are slower GPIOs.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct SpiPads {
    /// Alternate-function pad configuration.
    pub slew: SpiSlew,
    /// Maximum SCK rate including any additional routing constraint.
    pub max_hz: u32,
    /// Maximum SCK and data transition time at the design load.
    pub signal_ns: u32,
    /// Time allowed for a transition on the software-driven control pins.
    pub control_ns: u32,
}

/// Physical SPI connection.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct SpiPort {
    /// One-based SPI number.
    pub instance: u8,
    /// Component timings.
    pub device: SpiDevice,
    /// Electrical limits of the selected GPIO drive.
    pub pads: SpiPads,
}

/// Fastest realizable clock and limiting requirement.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Spi {
    /// Achieved SCK in Hz.
    pub hz: u32,
    /// Peripheral kernel divisor.
    pub divider: u32,
    /// Frequency ceiling before divider selection.
    pub limit_hz: u32,
    /// Requirement responsible for the ceiling.
    pub limiter: &'static str,
    /// Whole core cycles between asserting CS and starting SPI.
    pub setup_cycles: u32,
    /// Whole core cycles after completing SPI before releasing CS.
    pub hold_cycles: u32,
}

impl SpiPort {
    /// Bind one peripheral to its component and electrical constraint.
    pub const fn new(instance: u8, device: SpiDevice, pads: SpiPads) -> Self {
        Self {
            instance,
            device,
            pads,
        }
    }

    /// Peripheral bus name and rate before the SPI prescaler.
    pub const fn source(self, clocks: Clocks) -> (&'static str, u32) {
        match self.instance {
            1 => ("APB2", clocks.apb2),
            2 | 3 => ("APB1", clocks.apb1),
            _ => panic!("SPI instance has no configured clock domain"),
        }
    }

    /// The SPI prescaler can divide by powers of two from 2 through 256.
    /// The board selects a pad preset from its processor module. Its limit
    /// and the component timing in crates/drivers/timing.rs both apply.
    pub const fn resolve(self, clocks: Clocks) -> Spi {
        let (_, kernel) = self.source(clocks);
        let d = self.device;
        assert!(
            self.pads.signal_ns <= d.edge_ns,
            "SPI GPIO rise/fall time exceeds device limit at the design load"
        );
        let (limit_hz, limiter) = if self.pads.max_hz < d.max_hz() {
            (self.pads.max_hz, "board GPIO")
        } else {
            (d.max_hz(), d.name)
        };
        let mut divider = 2;
        while kernel.div_ceil(divider) > limit_hz {
            assert!(
                divider < 256,
                "SPI cannot satisfy device or board timing even at /256"
            );
            divider *= 2;
        }
        Spi {
            hz: kernel / divider,
            divider,
            limit_hz,
            limiter,
            setup_cycles: clocks
                .cycles_for_ns(self.pads.control_ns + larger((d.select_ns.0, d.address_ns.0))),
            hold_cycles: clocks
                .cycles_for_ns(self.pads.control_ns + larger((d.select_ns.1, d.address_ns.1))),
        }
    }
}
