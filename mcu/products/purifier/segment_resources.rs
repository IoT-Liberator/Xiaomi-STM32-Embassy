//! Compose the cooperative purifier's hardware resources before startup.
use bus_config::{Clocks, Uart, Watchdog};
use processors::resources::{Resource, ResourceError, ResourceResolver, Selection, TimerChannel};
use stm32f0_wiring::{I2cSetup, Pin};

use crate::boards::segment_pins::{I2cPads, SegmentPins, StandardI2c, TimerOutput};

/// Rate of the free-running millisecond pass clock.
pub const TIMEBASE_HZ: u32 = 1_000;
/// Timer counter rate for variable-frequency drive and fixed gate waveforms.
pub const WAVEFORM_HZ: u32 = 1_000_000;
/// Independent recovery when interrupts are masked.
pub const WATCHDOG_MS: u32 = 200;

const TIMEBASE_TIMER: u8 = 6;

/// A timer output resolved to the register adapter's validated route.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Waveform {
    /// Physical output pad.
    pub pin: Pin,
    /// Mux selected by the processor resolver.
    pub alternate_function: u8,
    /// Validated timer and comparison channel.
    pub timer: TimerChannel,
    /// TIM register base.
    pub base: u32,
    /// RCC APB1 enable mask.
    pub enable: u32,
    /// Zero-based divider for the waveform counter.
    pub prescaler: u16,
}

/// Timing and selected address consumed by an exclusive I²C client.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct I2cClient {
    /// Controller registers, pads and timing.
    pub setup: I2cSetup,
    /// Unshifted seven-bit address.
    pub address: u8,
    /// Electrical configuration of SCL and SDA.
    pub pads: I2cPads,
}

impl I2cClient {
    const fn new(route: StandardI2c, clocks: Clocks) -> Self {
        Self {
            setup: route.setup(clocks),
            address: route.devices[0].address,
            pads: route.pads,
        }
    }
}

/// The cooperative pass and cutoff use TIM6, SysTick and IWDG.
/// All external interrupts stay masked, including DMA and timer interrupts.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Safety {
    /// Reserved timer instance for the pass timebase.
    pub timebase_timer: u8,
    /// Timebase timer register base.
    pub timebase_base: u32,
    /// RCC APB1 enable mask for the timebase.
    pub timebase_enable: u32,
    /// Zero-based divider for the millisecond clock.
    pub timebase_prescaler: u16,
    /// Free-running timer ARR.
    pub timebase_reload: u16,
    /// Core exception cutoff after a stalled cooperative pass.
    pub systick_reload: u32,
    /// Independent watchdog reload and prescaler.
    pub watchdog: Watchdog,
}

/// The settings passed to both the register adapter and host inspection.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SegmentResources {
    /// Motor demand output.
    pub motor: Waveform,
    /// Buzzer gate output.
    pub buzzer: Waveform,
    /// Radio 8N1 line settings.
    pub radio: Uart,
    /// Particle sensor 8N1 line settings.
    pub particles: Uart,
    /// DMA1 channel for the polled radio receive ring.
    pub radio_dma_channel: u8,
    /// Exclusive EEPROM controller and target.
    pub eeprom: I2cClient,
    /// Exclusive single-shot climate client and its acquisition constraints, when fitted.
    pub climate: Option<(I2cClient, crate::sensors::Sht4xAcquisition)>,
    /// Cooperative timebase, cutoff and watchdog setup.
    pub safety: Safety,
}

macro_rules! resolved {
    ($result:expr) => {
        match $result {
            Ok(value) => value,
            Err(error) => return Err(error),
        }
    };
}

const fn reserve(
    resolver: &mut ResourceResolver,
    role: &'static str,
    pin: Pin,
) -> Result<(), ResourceError> {
    let (port, pad) = pin.port_pad();
    resolver.reserve_pin(role, port, pad)
}

const fn reserve_optional(
    resolver: &mut ResourceResolver,
    role: &'static str,
    pin: Option<Pin>,
) -> Result<(), ResourceError> {
    match pin {
        Some(pin) => reserve(resolver, role, pin),
        None => Ok(()),
    }
}

const fn waveform(
    resolver: &mut ResourceResolver,
    role: &'static str,
    route: TimerOutput,
    clocks: Clocks,
) -> Result<Waveform, ResourceError> {
    let (port, pad) = route.pin.port_pad();
    // Keep the observed channel even if the pad has another mux. Startup
    // binds the motor cutoff to this timer, and each variable-period output
    // owns its counter. A different route needs its own stop-timing evidence.
    let output = resolved!(resolver.timer_output(
        role,
        port,
        pad,
        Selection::On(TimerChannel {
            timer: route.timer,
            channel: route.channel,
        }),
    ));
    let (base, enable) = match output.timer.timer {
        3 => (0x4000_0400, 1 << 1),
        14 => (0x4000_2000, 1 << 8),
        timer => {
            return Err(ResourceError::Unsupported {
                owner: role,
                resource: Resource::Timer(timer),
            });
        }
    };
    Ok(Waveform {
        pin: route.pin,
        alternate_function: output.af,
        timer: output.timer,
        base,
        enable,
        prescaler: clocks.prescaler(WAVEFORM_HZ),
    })
}

/// Resolve the wiring of the register-based adapter and reserve every pad it owns.
///
/// # Errors
/// Returns the conflicting owner or impossible route reported by the processor resolver.
pub const fn resolve(
    pins: &SegmentPins,
    clocks: Clocks,
    resolver: &mut ResourceResolver,
) -> Result<SegmentResources, ResourceError> {
    let motor = resolved!(waveform(resolver, "motor drive", pins.motor.drive, clocks));
    let buzzer = resolved!(waveform(resolver, "buzzer", pins.buzzer, clocks));
    resolved!(resolver.reserve_timer("cooperative pass timebase", TIMEBASE_TIMER));
    resolved!(reserve(resolver, "motor feedback", pins.motor.feedback));
    resolved!(reserve(resolver, "filter contact", pins.door.pin));
    resolved!(reserve(resolver, "primary key", pins.keys[0]));
    resolved!(reserve(resolver, "secondary key", pins.keys[1]));
    resolved!(reserve_optional(
        resolver,
        "particle control",
        pins.particles.control
    ));
    resolved!(reserve_optional(resolver, "held-low output", pins.held_low));
    resolved!(reserve_optional(
        resolver,
        "normal boot strap",
        pins.normal_boot_high
    ));
    if let Some(panel) = pins.panel {
        resolved!(reserve(resolver, "panel clock", panel.clock));
        resolved!(reserve(resolver, "panel data", panel.data));
        resolved!(reserve_optional(resolver, "panel strobe", panel.strobe));
    }
    resolved!(resolver.reserve_uart("radio", pins.radio_uart.instance));
    resolved!(resolver.reserve_uart("particle sensor", pins.particles.uart.instance));
    resolved!(reserve(resolver, "radio TX", pins.radio_uart.tx));
    resolved!(reserve(resolver, "radio RX", pins.radio_uart.rx));
    resolved!(reserve(resolver, "particles TX", pins.particles.uart.tx));
    resolved!(reserve(resolver, "particles RX", pins.particles.uart.rx));
    let mut i = 0;
    while i < pins.i2c.len() {
        let route = pins.i2c[i];
        let owner = match route.client() {
            Ok(name) => name,
            Err(reason) => {
                return Err(ResourceError::Unsupported {
                    owner: reason,
                    resource: Resource::I2c(route.instance),
                });
            }
        };
        resolved!(resolver.reserve_i2c(owner, route.instance));
        resolved!(reserve(resolver, owner, route.scl));
        resolved!(reserve(resolver, owner, route.sda));
        i += 1;
    }
    let dma =
        resolved!(resolver.uart_rx_dma("radio RX ring", pins.radio_uart.instance, Selection::Any));

    Ok(SegmentResources {
        motor,
        buzzer,
        radio: stm32f0_wiring::uart_timing(clocks, pins.radio_uart),
        particles: stm32f0_wiring::uart_timing(clocks, pins.particles.uart),
        radio_dma_channel: dma.channel.channel,
        eeprom: I2cClient::new(pins.eeprom(), clocks),
        climate: match pins.climate() {
            Some(route) => Some((
                I2cClient::new(route, clocks),
                route.measurement.expect("validated SHT4x client"),
            )),
            None => None,
        },
        safety: Safety {
            timebase_timer: TIMEBASE_TIMER,
            timebase_base: 0x4000_1000,
            timebase_enable: 1 << 4,
            timebase_prescaler: clocks.prescaler(TIMEBASE_HZ),
            timebase_reload: u16::MAX,
            systick_reload: clocks.systick(purifier_core::deadline::SUPERVISOR_DEADLINE_MS),
            watchdog: clocks.watchdog(WATCHDOG_MS),
        },
    })
}

#[cfg(all(test, full_catalogue))]
mod tests {
    use super::*;
    use crate::boards::{MB4_BOARD, Routing};

    const PINS: SegmentPins = match MB4_BOARD.routing {
        Routing::Segment(pins) => *pins,
        Routing::Hal(..) => panic!("test requires the cooperative adapter"),
    };

    #[test]
    fn wait_changes_only_the_acquisition_time() {
        use crate::boards::RMB1_BOARD;
        const BASE: SegmentPins = match RMB1_BOARD.routing {
            Routing::Segment(pins) => *pins,
            Routing::Hal(..) => panic!("test requires the cooperative adapter"),
        };
        const CLIENT: StandardI2c = StandardI2c {
            measurement: Some(drv_sht4x::Acquisition {
                wait: drv_sht4x::Wait::Ms20,
                ..BASE.climate().unwrap().measurement.unwrap()
            }),
            ..BASE.climate().unwrap()
        };
        const REPLACEMENT: SegmentPins = SegmentPins {
            i2c: &[BASE.eeprom(), CLIENT],
            ..BASE
        };
        let plan = |pins| {
            let mut resolver = ResourceResolver::new(*RMB1_BOARD.processor, RMB1_BOARD.clocks);
            resolve(pins, RMB1_BOARD.clocks, &mut resolver).unwrap()
        };
        let mut expected = plan(&BASE);
        let (_, acquisition) = expected.climate.as_mut().unwrap();
        assert_eq!(acquisition.delay_ms(), 10);
        assert_eq!(acquisition.all_ones, drv_sht4x::AllOnes::Reject);
        acquisition.wait = drv_sht4x::Wait::Ms20;
        assert_eq!(plan(&REPLACEMENT), expected);
    }

    #[test]
    fn a_single_shot_policy_only_belongs_to_a_climate_client() {
        let mut eeprom = PINS.eeprom();
        eeprom.measurement = Some(drv_sht4x::Acquisition {
            wait: drv_sht4x::Wait::Ms10,
            all_ones: drv_sht4x::AllOnes::Reject,
        });
        assert_eq!(
            eeprom.client(),
            Err("only an SHT4x attachment selects a single-shot conversion"),
        );
        let Routing::Segment(pins) = crate::boards::RMB1_BOARD.routing else {
            panic!("test requires the cooperative adapter")
        };
        let mut climate = pins.climate().unwrap();
        climate.measurement = None;
        assert_eq!(
            climate.client(),
            Err("SHT4x attachment requires a measurement policy"),
        );
    }

    #[test]
    fn a_conflicting_pad_names_both_owners() {
        let mut pins = PINS;
        pins.keys[0] = pins.motor.drive.pin;
        let mut resolver = ResourceResolver::new(*MB4_BOARD.processor, MB4_BOARD.clocks);
        assert_eq!(
            resolve(&pins, MB4_BOARD.clocks, &mut resolver),
            Err(ResourceError::Conflict {
                owner: "primary key",
                prior: "motor drive",
                resource: Resource::Pin { port: 1, pin: 0 },
            }),
        );
    }

    #[test]
    fn two_signals_of_the_same_owner_cannot_share_a_pad() {
        const COLLISION: StandardI2c = {
            let mut eeprom = PINS.eeprom();
            eeprom.sda = eeprom.scl;
            eeprom
        };
        let mut pins = PINS;
        pins.i2c = &[COLLISION];
        let mut resolver = ResourceResolver::new(*MB4_BOARD.processor, MB4_BOARD.clocks);
        assert_eq!(
            resolve(&pins, MB4_BOARD.clocks, &mut resolver),
            Err(ResourceError::Conflict {
                owner: "EEPROM",
                prior: "EEPROM",
                resource: Resource::Pin { port: 1, pin: 10 },
            }),
        );
    }

    #[test]
    fn distinct_pads_cannot_hide_a_shared_uart_controller() {
        let mut pins = PINS;
        pins.particles.uart =
            stm32f0_wiring::UartPins::on(1, Pin::Pa(9), Pin::Pa(10), pins.particles.uart.baud);
        let mut resolver = ResourceResolver::new(*MB4_BOARD.processor, MB4_BOARD.clocks);
        assert_eq!(
            resolve(&pins, MB4_BOARD.clocks, &mut resolver),
            Err(ResourceError::Conflict {
                owner: "particle sensor",
                prior: "radio",
                resource: Resource::Uart(1),
            }),
        );
    }
}
