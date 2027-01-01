//! One active plan per product. Resource claims have no HAL handles or side effects.
//!
//! The motor and cutoff timer pair, PWM channels, time driver and interrupt
//! vectors are fixed to the routes exercised by the board's safety tests.
//! Dispatch and executor vectors schedule software and claim no external pads.
//! A valid alternate function alone cannot certify another timing route.
//! Trace a claim from a board to its hardware binding
//!
//! Start at `Product::resolve_resources`. The buffered adapter calls `buffered`
//! below. The register adapter calls the sibling segment_resources.rs.
//! Both use mcu/processors/resources. Its routes.rs describes the supported
//! mux, trigger, DMA and vector choices for the installed processor.
//!
//! | Requirement | Allocator in processors/resources | Hardware consumer |
//! | --- | --- | --- |
//! | GPIO ownership and mode | mod.rs `reserve_pin` | board/pinout.rs and init.rs |
//! | Indicator duty and period | timers.rs `pwm` via boards/purifier/indicators.rs | drivers/lights/mod.rs |
//! | Motor timer and cutoff | timers.rs `timer_output` and `gate` | drivers/fan/gated_timer.rs and drivers/deadline.rs |
//! | Display SPI TX | buses.rs `spi_tx_dma` | board/pinout.rs `display_binding` |
//! | Contact and feedback edges | interrupts.rs `exti` and `reserve_irq` | drivers/contacts/interrupts.rs |
//!
//! Consumer paths start in mcu/boards/purifier-boards/src. The sibling
//! build/bindings.rs generates the grouped interrupt and DMA bindings.
//! On a register board follow `uart_rx_dma` in buses.rs to radio.rs in
//! mcu/apps/purifier/src/runtime/cooperative. Its registers.rs applies GPIO
//! and timer settings. Its boot.rs owns the independent cutoff.
//!
//! The SPI TX adapter currently supports one DMA route per processor.
//! `Selection::Any` accepts it only if free. PWM resolution is a preference
//! within the declared carrier period, not a channel choice.
use crate::boards::Schematic;
use crate::{
    Product,
    boards::{Routing, indicators},
    segment_resources,
};
use processors::{
    PeripheralMap,
    resources::{
        DmaRoute, ExtiRoute, GateRoute, Irq, Resource, ResourceError, ResourceResolver, Selection,
        TimerOutput, gpio, timer_irq, uart_irq,
    },
};

pub use priorities::*;

mod motor;

/// Interrupt classes used by the independent supervisor and the HAL.
mod priorities {
    /// Default on a line without a priority override.
    pub const DEFAULT: u8 = 2;
    /// Deferred dispatch outside the deadline handler.
    pub const DISPATCH: u8 = 5;
    /// Motor executor.
    pub const EXECUTOR: u8 = 6;
    /// Buffered serial and dedicated touch.
    pub const INPUT: u8 = 7;
}

/// Resolved peripheral and interrupt bindings for buffered hardware.
#[derive(Clone, Copy, Debug)]
pub struct Buffered {
    /// Compare output, channel and AF.
    pub motor: TimerOutput,
    /// Speed conversion bound to this board's timer input.
    pub drive: crate::motor::MotorProfile,
    /// TRGO gate and deadline interrupt.
    pub cutoff: GateRoute,
    /// Dedicated tone timer.
    pub buzzer: TimerOutput,
    /// Tone update vector.
    pub buzzer_irq: Irq,
    /// Additional shared tone update handler, when used by the HAL.
    pub shared_tone_irq: Option<Irq>,
    /// Monotonic time driver.
    pub timebase_irq: Irq,
    /// Dispatch and executor software vectors.
    pub dispatch: Irq,
    /// Motor executor vector.
    pub executor: Irq,
    /// Radio, particles and optional gesture UART interrupts.
    pub serial_irqs: [Option<Irq>; 3],
    /// Display transfer when wired.
    pub display: Option<DmaRoute>,
    /// Fan speed input.
    pub feedback: ExtiRoute,
    /// Door switch.
    pub door: ExtiRoute,
    /// Touch input or front button.
    pub key: ExtiRoute,
    /// Additional safety input when wired.
    pub lid: Option<ExtiRoute>,
}

/// Resolved electrical routes and peripheral settings.
#[derive(Clone, Copy, Debug)]
pub struct Resources {
    /// Native program, vector and SRAM boundaries.
    pub memory: crate::memory::MemoryLayout,
    /// UART storage and servicing requirements for the active protocol and executor.
    pub transport: crate::transport::Ports,
    /// PWM periods, AF and duty conversion.
    pub indicators: indicators::Resolved,
    adapter: Adapter,
}

#[derive(Clone, Copy, Debug)]
enum Adapter {
    Buffered(Buffered),
    Register(segment_resources::SegmentResources),
}

impl Resources {
    /// Interrupt-owned peripherals on a buffered adapter.
    pub const fn buffered(&self) -> Option<Buffered> {
        match self.adapter {
            Adapter::Buffered(plan) => Some(plan),
            Adapter::Register(_) => None,
        }
    }

    /// Register-owned peripherals on a cooperative adapter.
    pub const fn segment(&self) -> Option<segment_resources::SegmentResources> {
        match self.adapter {
            Adapter::Register(plan) => Some(plan),
            Adapter::Buffered(_) => None,
        }
    }
}

macro_rules! claim {
    ($result:expr) => {
        match $result {
            Ok(route) => route,
            Err(error) => return Err(error),
        }
    };
}

impl Product {
    /// Use the same timer configuration in the supervisor, driver and inspection.
    pub const fn resolved_drive(&self) -> crate::motor::MotorProfile {
        match self.resolve_resources() {
            Ok(resources) => {
                resources
                    .buffered()
                    .expect("motor requires a buffered timer")
                    .drive
            }
            Err(_) => panic!("cannot bind motor to conflicting hardware resources"),
        }
    }

    /// Solve the complete active set before taking any peripheral handles.
    /// In mcu/processors/resources/, routes.rs lists trigger, DMA and IRQ
    /// bindings, timers.rs checks PWM periods and interrupts.rs checks claims.
    /// The typed adapter uses mcu/boards/purifier-boards/build/bindings.rs
    /// and src/board/pinout.rs. See segment_resources.rs for register I/O.
    pub const fn resolve_resources(&self) -> Result<Resources, ResourceError> {
        let board = self.board;
        let memory = self.memory_layout();
        let mut resolver = ResourceResolver::new(*board.processor, board.clocks);
        let adapter = match board.routing {
            Routing::Segment(pins) => Adapter::Register(claim!(segment_resources::resolve(
                pins,
                board.clocks,
                &mut resolver
            ))),
            Routing::Hal(..) => {
                let wiring = board
                    .schematic()
                    .expect("interrupt adapter needs a schematic");
                Adapter::Buffered(claim!(buffered(self, wiring, &mut resolver)))
            }
        };
        let indicators = claim!(indicators::resolve(board.indicators, &mut resolver));
        Ok(Resources {
            memory,
            transport: self.transport(),
            indicators,
            adapter,
        })
    }
}

const fn pad(
    resolver: &mut ResourceResolver,
    owner: &'static str,
    name: &str,
) -> Result<(), ResourceError> {
    let (port, pin) = gpio(name);
    resolver.reserve_pin(owner, port, pin)
}

const fn edge(
    resolver: &mut ResourceResolver,
    owner: &'static str,
    name: &str,
    priority: u8,
) -> Result<ExtiRoute, ResourceError> {
    let (port, pin) = gpio(name);
    resolver.exti(owner, port, pin, priority)
}

const fn timer_vector(
    resolver: &mut ResourceResolver,
    owner: &'static str,
    hal: PeripheralMap,
    timer: u8,
) -> Result<Irq, ResourceError> {
    let Some(irq) = timer_irq(hal, timer) else {
        return Err(ResourceError::Unsupported {
            owner,
            resource: Resource::Timer(timer),
        });
    };
    claim!(resolver.reserve_irq(owner, irq, DEFAULT));
    Ok(irq)
}

const fn buffered(
    product: &Product,
    wiring: Schematic,
    r: &mut ResourceResolver,
) -> Result<Buffered, ResourceError> {
    let board = product.board;
    let hal = board.processor.hal;
    let (port, pin) = gpio(wiring.fan);
    let motor = claim!(r.timer_output("motor", port, pin, Selection::On(wiring.motor_output)));
    let cutoff = claim!(r.gate("motor cutoff", motor.timer, wiring.deadline));
    claim!(r.reserve_timer("time driver", wiring.timebase));
    let timebase_irq = claim!(timer_vector(r, "time driver", hal, wiring.timebase));
    let dispatch = wiring
        .dispatch
        .irq(hal)
        .expect("unsupported motor dispatch vector");
    let executor = wiring
        .executor
        .irq(hal)
        .expect("unsupported motor executor vector");
    claim!(r.reserve_irq("motor dispatch", dispatch, DISPATCH));
    claim!(r.reserve_irq("motor executor", executor, EXECUTOR));

    let (port, pin) = gpio(wiring.buzzer);
    let buzzer = claim!(r.timer_output("buzzer", port, pin, Selection::On(wiring.tone)));
    // The tone driver implements update interrupts and clock enables for
    // these two timer families. A valid PWM alternate alone is insufficient.
    if !matches!(buzzer.timer.timer, 8 | 14) {
        return Err(ResourceError::Unsupported {
            owner: "buzzer driver",
            resource: Resource::Timer(buzzer.timer.timer),
        });
    }
    let buzzer_irq = claim!(timer_vector(r, "buzzer", hal, buzzer.timer.timer));
    // The F4 HAL also installs a handler on the shared TIM8/TIM13 update
    // vector. Indicator PWM does not use this interrupt.
    let shared_tone_irq = if matches!(hal, PeripheralMap::Stm32f412re) && buzzer.timer.timer != 8 {
        Some(claim!(timer_vector(r, "shared tone update", hal, 8)))
    } else {
        None
    };
    let feedback = claim!(edge(
        r,
        "motor",
        wiring.pin("tach").expect("motor feedback"),
        DEFAULT
    ));
    let door = claim!(edge(
        r,
        "door",
        wiring.pin("door").expect("filter door"),
        DEFAULT
    ));
    let key = claim!(edge(
        r,
        "key",
        wiring.pin("key").expect("primary key"),
        if wiring.touch_irq { INPUT } else { DEFAULT }
    ));
    let lid = match wiring.pin("lid") {
        Some(pin) => Some(claim!(edge(r, "lid", pin, DEFAULT))),
        None => None,
    };
    let mut i = 0;
    while i < wiring.i2c.len() {
        let bus = wiring.i2c[i];
        let _ = board.buses.i2c_port(bus.instance).v1(board.clocks);
        claim!(r.reserve_i2c("I2C bus", bus.instance));
        claim!(pad(r, "I2C clock", bus.scl));
        claim!(pad(r, "I2C data", bus.sda));
        i += 1;
    }
    if let Some(instance) = wiring.diagnostic_instance {
        claim!(r.reserve_uart("diagnostic", instance));
    }
    i = 0;
    let mut serial_irqs = [None; 3];
    while i < wiring.serial.len() {
        let uart = wiring.serial[i];
        let _ = board.buses.uart_port(uart.instance).resolve(board.clocks);
        claim!(r.reserve_uart(uart.controller, uart.instance));
        claim!(pad(r, uart.controller, uart.tx));
        claim!(pad(r, uart.controller, uart.rx));
        let mut j = 0;
        while j < uart.control.len() {
            claim!(pad(r, uart.controller, uart.control[j].1));
            j += 1;
        }
        let Some(irq) = uart_irq(hal, uart.instance) else {
            return Err(ResourceError::Unsupported {
                owner: uart.controller,
                resource: Resource::Uart(uart.instance),
            });
        };
        claim!(r.reserve_irq(uart.controller, irq, INPUT));
        serial_irqs[i] = Some(irq);
        i += 1;
    }
    // EXTIs and indicator compare outputs own their pads together with the
    // peripheral. Claim the ordinary GPIO and bus signals exactly once.
    i = 0;
    while i < wiring.pins.len() {
        let (role, pin) = wiring.pins[i];
        if !matches!(role.as_bytes(), b"door" | b"tach" | b"lid" | b"key") {
            claim!(pad(r, role, pin));
        }
        i += 1;
    }
    i = 0;
    while i < wiring.reserved_pads.len() {
        let (role, pin) = wiring.reserved_pads[i];
        claim!(pad(r, role, pin));
        i += 1;
    }
    i = 0;
    if let Some(pin) = wiring.handoff_high {
        let (port, _) = gpio(pin);
        assert!(
            port <= 3 && matches!(hal, PeripheralMap::Stm32f103rc | PeripheralMap::Stm32f103re),
            "held pad at handoff requires a supported GD32 GPIO bank"
        );
        claim!(pad(r, "loader handoff", pin));
    }
    while i < wiring.hold_high.len() {
        claim!(pad(r, "held output", wiring.hold_high[i]));
        i += 1;
    }
    if let Some(pin) = wiring.pulled_high {
        claim!(pad(r, "pulled high", pin));
    }
    i = 0;
    while i < wiring.untouched.len() {
        claim!(pad(r, "unconfigured", wiring.untouched[i]));
        i += 1;
    }
    let display = match board.buses.spi {
        Some(spi) => {
            let _ = spi.resolve(board.clocks);
            assert!(
                matches!(wiring.display_geometry, Some((128, 96))),
                "display driver requires a 128 by 96 panel"
            );
            claim!(r.reserve_spi("display", spi.instance));
            let dma = claim!(r.spi_tx_dma("display", spi.instance, Selection::Any));
            claim!(r.reserve_irq("display", dma.irq, DEFAULT));
            Some(dma)
        }
        None => None,
    };
    Ok(Buffered {
        serial_irqs,
        motor,
        drive: motor::resolve(product.drive, board.clocks),
        cutoff,
        timebase_irq,
        dispatch,
        executor,
        buzzer,
        buzzer_irq,
        shared_tone_irq,
        feedback,
        key,
        door,
        lid,
        display,
    })
}
