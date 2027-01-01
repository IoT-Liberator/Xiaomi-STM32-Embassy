//! Shared two-wire buses. An observed Standard-mode installation does not
//! establish pull-up strength or edge times for Fast mode.
use crate::Clocks;

/// A stable role key assigned by the component declaration, independent of its label.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct I2cRole(&'static str);

impl I2cRole {
    /// Define a machine-readable role key.
    pub const fn new(key: &'static str) -> Self {
        Self(key)
    }

    /// The stable key used in diagnostics.
    pub const fn key(self) -> &'static str {
        self.0
    }

    /// Compare role identities during compile-time validation.
    pub const fn matches(self, other: Self) -> bool {
        let a = self.0.as_bytes();
        let b = other.0.as_bytes();
        if a.len() != b.len() {
            return false;
        }
        let mut i = 0;
        while i < a.len() {
            if a[i] != b[i] {
                return false;
            }
            i += 1;
        }
        true
    }
}

/// A device address and its physical controller number.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct I2cRoute {
    /// One-based controller number.
    pub instance: u8,
    /// Seven-bit address.
    pub address: u8,
}

/// Two declarations match the same role in the requested scope.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct AmbiguousI2cRole {
    /// The role found twice.
    pub role: I2cRole,
    /// First matching route.
    pub first: I2cRoute,
    /// Second matching route.
    pub second: I2cRoute,
}

/// Physical limits of a serial memory. An observed address range cannot
/// establish the capacity or the write-page boundary.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct SerialMemory {
    /// Internal address bytes, excluding the slave address.
    pub address_bytes: u8,
    /// Fitted capacity in bytes, if identified.
    pub capacity: Option<usize>,
    /// Bytes per write page, if established for the fitted part.
    pub page_bytes: Option<usize>,
}

/// One target including any device probed during discovery.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct I2cDevice {
    /// Role consumed by firmware and simulation.
    pub role: I2cRole,
    /// Driver or component name.
    pub name: &'static str,
    /// Seven-bit address.
    pub address: u8,
    /// Address space, for devices with a memory interface.
    pub memory: Option<SerialMemory>,
    /// Fastest supported mode of the driver, in Hz.
    pub max_hz: u32,
}

impl I2cDevice {
    /// Bind the driver contract to the seven-bit address on this board.
    pub const fn at(self, address: u8) -> Self {
        assert!(address < 128, "I2C address exceeds seven bits");
        Self { address, ..self }
    }
}

/// All participants and the board's supported electrical mode.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct I2cBus {
    /// One-based controller number.
    pub instance: u8,
    /// Fixed and discoverable devices wired to these pins.
    pub devices: &'static [I2cDevice],
    board_max_hz: u32,
}

impl I2cBus {
    /// Retrieve the memory at a routed slave address, regardless of bus order.
    pub const fn memory_at(self, address: u8) -> Option<SerialMemory> {
        let mut i = 0;
        while i < self.devices.len() {
            if self.devices[i].address == address {
                return self.devices[i].memory;
            }
            i += 1;
        }
        None
    }

    /// Standard-mode wiring.
    pub const fn standard(instance: u8, devices: &'static [I2cDevice]) -> Self {
        Self {
            instance,
            devices,
            board_max_hz: 100_000,
        }
    }

    /// Fast-mode wiring. A slower device still caps the entire bus.
    pub const fn fast(instance: u8, devices: &'static [I2cDevice]) -> Self {
        Self {
            instance,
            devices,
            board_max_hz: 400_000,
        }
    }

    /// Find exactly one device of this role, optionally on a specific controller.
    pub const fn route(
        buses: &[Self],
        role: I2cRole,
        instance: Option<u8>,
    ) -> Result<Option<I2cRoute>, AmbiguousI2cRole> {
        let mut found = None;
        let mut i = 0;
        while i < buses.len() {
            let bus = buses[i];
            if !matches!(instance, Some(instance) if bus.instance != instance) {
                let mut j = 0;
                while j < bus.devices.len() {
                    let device = bus.devices[j];
                    if device.role.matches(role) {
                        let route = I2cRoute {
                            instance: bus.instance,
                            address: device.address,
                        };
                        if let Some(first) = found {
                            return Err(AmbiguousI2cRole {
                                role,
                                first,
                                second: route,
                            });
                        }
                        found = Some(route);
                    }
                    j += 1;
                }
            }
            i += 1;
        }
        Ok(found)
    }

    /// Reject role ambiguity anywhere in the supplied assembly.
    pub const fn check_roles(buses: &[Self]) -> Result<(), AmbiguousI2cRole> {
        let mut i = 0;
        while i < buses.len() {
            let mut j = 0;
            while j < buses[i].devices.len() {
                let role = buses[i].devices[j].role;
                if let Err(error) = Self::route(buses, role, None) {
                    return Err(error);
                }
                j += 1;
            }
            i += 1;
        }
        Ok(())
    }

    /// Reject duplicate controllers and addresses before timing or routing.
    pub const fn check_addresses(buses: &[Self]) -> Result<(), &'static str> {
        let mut i = 0;
        while i < buses.len() {
            let bus = buses[i];
            let mut j = 0;
            while j < i {
                if buses[j].instance == bus.instance {
                    return Err("I2C controller declared more than once");
                }
                j += 1;
            }
            j = 0;
            while j < bus.devices.len() {
                let address = bus.devices[j].address;
                if address >= 128 {
                    return Err("I2C address exceeds seven bits");
                }
                let mut k = 0;
                while k < j {
                    if bus.devices[k].address == address {
                        return Err("two I2C devices use the same address on one controller");
                    }
                    k += 1;
                }
                j += 1;
            }
            i += 1;
        }
        Ok(())
    }

    const fn resolve(self) -> (u32, &'static str) {
        assert!(!self.devices.is_empty(), "I2C bus has no participants");
        let mut cap = (self.board_max_hz, "board wiring");
        let mut i = 0;
        while i < self.devices.len() {
            let device = self.devices[i];
            assert!(device.address < 128, "I2C address exceeds seven bits");
            if device.max_hz < cap.0 {
                cap = (device.max_hz, device.name);
            }
            i += 1;
        }
        assert!(cap.0 >= 100_000, "I2C device cannot use Standard mode");
        (if cap.0 >= 400_000 { 400_000 } else { 100_000 }, cap.1)
    }

    /// Highest common mode of the bus, in Hz.
    pub const fn hz(self) -> u32 {
        self.resolve().0
    }

    /// The participant or electrical constraint that limits this bus.
    pub const fn limiter(self) -> &'static str {
        self.resolve().1
    }

    /// V1 master: FREQ in MHz, CCR with 2:1 low/high for Fast mode,
    /// TRISE. At 60 MHz the GD32 implementation caps TRISE at 60.
    pub const fn v1(self, clocks: Clocks) -> (u8, u16, u8) {
        let mhz = clocks.apb1 / 1_000_000;
        assert!(mhz >= 2 && mhz <= 60, "I2C FREQ outside controller range");
        let (ccr, rise) = if self.hz() == 400_000 {
            assert!(mhz >= 4, "I2C Fast mode needs at least 4 MHz");
            (
                0x8000 | clocks.apb1.div_ceil(3 * self.hz()),
                mhz * 3 / 10 + 1,
            )
        } else {
            let rise = if mhz == 60 { mhz } else { mhz + 1 };
            (clocks.apb1.div_ceil(2 * self.hz()), rise)
        };
        (mhz as u8, ccr as u16, rise as u8)
    }
}

/// STM32F0 Standard mode, analog filter enabled, digital filter off.
/// AN4235 §2.2.4, using the full 1000/300 ns rise/fall budget and the fastest
/// possible synchronizer for SCL. Actual edges can only extend that period.
pub const fn standard_timingr(kernel_hz: u32) -> u32 {
    const NS: u64 = 1_000_000_000;
    const RISE: u64 = 1000;
    const FALL: u64 = 300;
    const FILTER_MIN: u64 = 50;
    const FILTER_MAX: u64 = 260;
    let hz = kernel_hz as u64;
    assert!(
        hz >= 2_000_000 && hz <= 48_000_000,
        "I2C TIMINGR needs a 2..48 MHz kernel"
    );
    // All intervals are expressed in ns × kernel Hz to avoid intermediate
    // rounding. Choose the smallest prescaler that fits the setup field.
    let setup = (RISE + 250) * hz;
    let prescale = setup.div_ceil(16 * NS);
    let tick = prescale * NS;
    let scldel = setup.div_ceil(tick) - 1;
    let sdadel = ((FALL - FILTER_MIN) * hz)
        .saturating_sub(3 * NS)
        .div_ceil(tick);
    assert!(
        sdadel <= 15 && sdadel * tick + 4 * NS <= (3450 - RISE - FILTER_MAX) * hz,
        "I2C SDADEL cannot meet data hold and valid times"
    );
    // Use two kernel cycles per transition. Even without any analog
    // delay the bus stays within the limit. Favour the low phase.
    let sync = 2 * NS;
    let period = (10_000 * hz - 2 * sync).div_ceil(tick);
    let high = period / 2;
    let low = period - high;
    assert!(
        high <= 256 && high * tick + sync >= 4000 * hz,
        "I2C SCLH cannot satisfy Standard mode"
    );
    assert!(
        low <= 256 && low * tick + sync >= 4700 * hz,
        "I2C SCLL cannot satisfy Standard mode"
    );
    (((prescale - 1) << 28) | (scldel << 20) | (sdadel << 16) | ((high - 1) << 8) | (low - 1))
        as u32
}
