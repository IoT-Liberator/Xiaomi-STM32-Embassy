//! Fixed-rate 8N1 links using 16× oversampling.
use crate::Clocks;

/// UART data contract.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct UartDevice {
    /// Peripheral role.
    pub name: &'static str,
    /// Requested bits per second.
    pub baud: u32,
}

/// Physical serial routing.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct UartPort {
    /// One-based USART or UART number.
    pub instance: u8,
    /// Fixed-rate peer.
    pub device: UartDevice,
}

impl UartPort {
    /// Bind one peripheral to its peer.
    pub const fn new(instance: u8, device: UartDevice) -> Self {
        Self { instance, device }
    }

    /// USART1 and USART6 use APB2. Other active serial ports use APB1.
    pub const fn resolve(self, clocks: Clocks) -> Uart {
        let hz = match self.instance {
            1 | 6 => clocks.apb2,
            2..=5 => clocks.apb1,
            _ => panic!("UART instance has no configured clock domain"),
        };
        Uart::resolve(hz, self.device.baud)
    }
}

/// Actual line timing, excluding oscillator tolerance.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Uart {
    /// Nearest BRR register value.
    pub brr: u16,
    /// Actual bit rate rounded to whole baud.
    pub actual_baud: u32,
    /// Signed frequency difference in parts per million.
    pub error_ppm: i32,
}

impl Uart {
    /// Check the full start/data/stop frame against a half-bit drift.
    pub const fn resolve(hz: u32, baud: u32) -> Self {
        assert!(baud > 0, "UART baud rate must be nonzero");
        let brr = (hz as u64 + baud as u64 / 2) / baud as u64;
        assert!(
            brr >= 16 && brr <= 65_535,
            "UART BRR outside 16x oversampling range"
        );
        let target = brr as i64 * baud as i64;
        let delta = hz as i64 - target;
        assert!(
            delta.abs() * 20 < target,
            "UART BRR causes half a bit of drift over a 10-bit frame"
        );
        Self {
            brr: brr as u16,
            actual_baud: ((hz as u64 + brr / 2) / brr) as u32,
            error_ppm: (delta * 1_000_000 / target) as i32,
        }
    }
}
