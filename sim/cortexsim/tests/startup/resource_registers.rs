//! Register observations of the five buffered applications. Fixtures come
//! from the archived native transfers at 7be268c7cdea2a8b658d065552ad40388482a20c
//! in CortexSim a2e2691c, independently of board declarations and resolver
//! output. These checks cover programmed values, not electrical behavior.
use crate::harness::unit::Unit;
use cortexsim_core::system::System;

const TIM2: u32 = 0x4000_0000;
const TIM3: u32 = 0x4000_0400;
const TIM4: u32 = 0x4000_0800;
const TIM5: u32 = 0x4000_0c00;
const ISER: u32 = 0xe000_e100;
const IPR: u32 = 0xe000_e400;

/// A running drive, the independent cutoff, and the task timebase.
struct Drive {
    timer: u32,
    pad: (u8, u8, u8),
    channel: u32,
    gate: u32,
    deadline: u32,
    deadline_irq: u32,
    timebase: u32,
    tick_mhz: u32,
}

fn drive(id: &str) -> Drive {
    let (timer, pad, channel, gate, deadline, deadline_irq, timebase, tick_mhz) = match id {
        "mb3" => (
            TIM5,
            (0, 1, 2),
            0x10,
            0x25,
            TIM4,
            30,
            TIM2,
            firmware_scenarios::clock_trial::selected().mhz,
        ),
        // CH2 is enabled with inverted polarity on PB5.
        "meb1" => (TIM3, (1, 5, 2), 0x30, 0x35, TIM4, 30, TIM5, 72),
        "mb5" => (TIM2, (0, 1, 0), 0x10, 0x35, TIM4, 30, TIM5, 72),
        "vb4" => (TIM4, (1, 8, 0), 0x100, 0x25, TIM3, 29, TIM5, 72),
        "za1" => (TIM2, (0, 1, 0), 0x10, 0x35, TIM4, 30, TIM5, 120),
        _ => panic!("missing drive fixture for {id}"),
    };
    Drive {
        timer,
        pad,
        channel,
        gate,
        deadline,
        deadline_irq,
        timebase,
        tick_mhz,
    }
}

fn read(sys: &System, address: u32) -> u32 {
    sys.p.probe_read(sys, address, 4)
}

fn enabled_irq(sys: &System, line: u32, priority: u32) {
    assert_ne!(
        read(sys, ISER + (line / 32) * 4) & (1 << (line % 32)),
        0,
        "IRQ {line} disabled"
    );
    assert_eq!(
        read(sys, IPR + (line & !3)) >> ((line % 4) * 8) & 0xff,
        priority,
        "IRQ {line} priority"
    );
}

#[test]
fn peripheral_resource_registers() {
    let mut unit = Unit::running();
    assert_eq!(unit.resets(), 0);
    let id = unit.id;
    let sys = &unit.board.b.mcu.sys;
    motor_pad_cutoff_and_executor_registers(id, sys);
    indicator_pwm_and_display_dma_registers(id, sys);
}

/// Watch the bus from reset. A stopped motor at the end of startup alone
/// would miss a short pulse from the HAL's initial timer period.
#[test]
fn the_first_motor_pulse_uses_the_requested_divider() {
    use crate::harness::{profile, run_ends::End, unit::MiioLink};
    const CCER: u32 = 0x20;
    const ENABLES: u32 = 0x1111; // CC1E, CC2E, CC3E, CC4E
    const UPDATE: (u32, u32) = (0x14, 1); // EGR.UG

    let mut unit = Unit::fresh();
    let power = unit.expected().power_bytes;
    unit.board.b.ee.borrow_mut().memory[power].fill(0);
    {
        let mut pms = unit.board.b.pms.borrow_mut();
        (pms.pm1, pms.pm25, pms.pm10) = (0, 0, 0);
    }
    let id = unit.id;
    let fixture = drive(id);
    let timer = fixture.timer;
    let sys = unit.board.b.mcu.sys.clone();
    sys.watch_writes(Some((timer, timer + 0x40)));
    let writes = || {
        sys.take_watched_writes()
            .into_iter()
            .map(|(_, address, value)| (address - timer, value))
            .collect::<Vec<_>>()
    };
    let enables_channel = |&(offset, value): &(u32, u32)| offset == CCER && value & ENABLES != 0;
    let check_start = || {
        let sequence = writes();
        let enable = sequence
            .iter()
            .position(enables_channel)
            .expect("no enabled fan channel");
        let [psc, arr, ccr] = profile::minimum_drive(id);
        assert!(
            sequence[..enable].ends_with(&[psc, arr, ccr, UPDATE]),
            "{id} channel enabled before the complete divider and update event: {sequence:?}"
        );
        assert_eq!(
            sequence[enable].1, fixture.channel,
            "{id} channel and polarity"
        );
        assert_eq!(read(&sys, timer + 8) & 0x77, fixture.gate);
    };

    unit.run(4000);
    assert_eq!(unit.board.episodes(), 0);
    assert!(!writes().iter().any(enables_channel));
    unit.on();
    check_start();
    assert_eq!(unit.board.episodes(), 1);

    unit.end(End::Fault);
    unit.run(1);
    assert_eq!(unit.clock(), 0);
    assert_eq!(unit.resets(), 1);
    assert!(writes()
        .iter()
        .any(|&(offset, v)| offset == CCER && v & ENABLES == 0));
    unit.run(8000);
    check_start();
    assert_eq!(unit.board.episodes(), 2);

    unit.door(true);
    unit.run(20);
    assert_eq!(unit.clock(), 0);
    unit.end(End::Fault);
    unit.run(4000);
    assert_eq!(unit.resets(), 2);
    assert!(!writes().iter().any(enables_channel));
    assert_eq!(unit.board.episodes(), 2);
}

fn motor_pad_cutoff_and_executor_registers(id: &str, sys: &System) {
    let fixture = drive(id);
    let (port, pin, alternate) = fixture.pad;

    if matches!(id, "mb3" | "meb1") {
        let gpio = 0x4002_0000 + u32::from(port) * 0x400;
        assert_eq!(read(sys, gpio) >> (pin * 2) & 3, 2, "{id} motor pad mode");
        let mux = gpio + 0x20 + u32::from(pin / 8) * 4;
        assert_eq!(
            read(sys, mux) >> ((pin % 8) * 4) & 15,
            u32::from(alternate),
            "{id} motor AF"
        );
    } else {
        let gpio = 0x4001_0800 + u32::from(port) * 0x400;
        let mode = gpio + u32::from(pin / 8) * 4;
        assert_eq!(
            read(sys, mode) >> ((pin % 8) * 4) & 15,
            10,
            "{id} motor pad AFIO configuration"
        );
    }

    assert_eq!(
        read(sys, fixture.timer + 0x20) & 0x3333,
        fixture.channel,
        "{id} motor enable and polarity"
    );
    assert_eq!(
        read(sys, fixture.timer + 0x08) & 0x77,
        fixture.gate,
        "{id} motor gate"
    );
    assert_eq!(
        read(sys, fixture.deadline + 0x04) & 0x70,
        0x10,
        "{id} cutoff TRGO"
    );
    assert_eq!(
        read(sys, fixture.deadline + 0x0c) & 3,
        3,
        "{id} cutoff update and compare IRQs"
    );
    assert_eq!(
        read(sys, fixture.deadline + 0x28),
        fixture.tick_mhz * 10 - 1,
        "{id} cutoff PSC"
    );
    assert_eq!(read(sys, fixture.deadline + 0x2c), 1999, "{id} cutoff ARR");
    assert_eq!(
        read(sys, fixture.deadline + 0x34),
        499,
        "{id} dispatch compare"
    );
    assert_eq!(
        read(sys, fixture.timebase + 0x28),
        fixture.tick_mhz - 1,
        "{id} timebase PSC"
    );
    assert_eq!(
        read(sys, fixture.timebase + 0x2c),
        65535,
        "{id} timebase ARR"
    );

    let executor = if matches!(id, "mb3" | "meb1") { 84 } else { 51 };
    enabled_irq(sys, fixture.deadline_irq, 0x00);
    enabled_irq(sys, 49, 0x50); // SDIO dispatch
    enabled_irq(sys, executor, 0x60);
    match id {
        "mb3" => {
            enabled_irq(sys, 37, 0x70); // Radio USART1
            enabled_irq(sys, 71, 0x70); // Particle USART6
            enabled_irq(sys, 23, 0x70); // Dedicated touch IRQ shares EXTI9_5
        }
        "meb1" => {
            enabled_irq(sys, 37, 0x70); // Radio USART1
            enabled_irq(sys, 38, 0x70); // Particle USART2
            enabled_irq(sys, 40, 0x20); // Touch shares the normal contact vector
        }
        "mb5" => {
            enabled_irq(sys, 37, 0x70); // Radio USART1
            enabled_irq(sys, 52, 0x70); // Particle UART4
        }
        "vb4" | "za1" => {
            enabled_irq(sys, 38, 0x70); // Radio or particle USART2
            enabled_irq(sys, 52, 0x70); // Particle or radio UART4
            if id == "za1" {
                enabled_irq(sys, 37, 0x70); // Gesture USART1
            }
        }
        _ => unreachable!(),
    }
}

/// Timer base, prescaler, reload and channel enables for the indicator banks.
type Pwm = (u32, u32, u32, u32);

fn indicator_pwm_and_display_dma_registers(id: &str, sys: &System) {
    let mb3_period = match firmware_scenarios::clock_trial::selected().mhz {
        48 => (7, 599),
        56 => (7, 699),
        96 => (14, 639),
        _ => unreachable!(),
    };
    let (psc, arr) = mb3_period;
    let mb3: &[Pwm] = &[
        (TIM3, psc, arr, 0x100),
        (0x4000_1c00, psc, arr, 1),
        (0x4000_2000, psc, arr, 1),
    ];
    let indicator: &[Pwm] = match id {
        "mb3" => mb3,
        "meb1" => &[
            (0x4001_0000, 719, 999, 0x10),
            (0x4001_0400, 719, 999, 0x110),
            (TIM2, 359, 999, 0x101),
        ],
        "mb5" => &[(TIM3, 71, 999, 0x101)],
        "vb4" => &[(0x4001_2c00, 71, 999, 0x1100)],
        "za1" => &[(TIM3, 119, 999, 0x1111)],
        _ => panic!("missing indicator fixture for {id}"),
    };
    for &(timer, prescaler, reload, channels) in indicator {
        assert_eq!(
            read(sys, timer) & 1,
            1,
            "{id} indicator timer {timer:#x} CEN"
        );
        assert_eq!(
            read(sys, timer + 0x28),
            prescaler,
            "{id} indicator timer {timer:#x} PSC"
        );
        assert_eq!(
            read(sys, timer + 0x2c),
            reload,
            "{id} indicator timer {timer:#x} ARR"
        );
        assert_eq!(
            read(sys, timer + 0x20) & 0x3333,
            channels,
            "{id} indicator timer {timer:#x} CCER"
        );
    }

    let (timer, prescaler, channel) = match id {
        "mb3" => (0x4001_0400, 0, 0x100),
        "meb1" => (0x4000_2000, 71, 0x1),
        "mb5" => (0x4001_3400, 71, 0x100),
        "vb4" => (0x4001_3400, 71, 0x1000),
        "za1" => (0x4001_3400, 119, 0x100),
        _ => unreachable!(),
    };
    assert_eq!(read(sys, timer) & 1, 0, "{id} idle buzzer counter stopped");
    assert_eq!(
        read(sys, timer + 0x20) & 0x3333,
        channel,
        "{id} buzzer channel"
    );
    assert_eq!(read(sys, timer + 0x28), prescaler, "{id} buzzer PSC");

    // Only check retained DMA configuration. The active transfer's enable
    // and completion flags are volatile once a display frame has finished.
    let target = if matches!(id, "mb3" | "meb1") {
        assert_eq!(
            read(sys, 0x4002_6070) >> 25 & 7,
            0,
            "{id} SPI TX DMA stream 4 request"
        );
        0x4002_6078 // DMA1 stream 4 PAR
    } else {
        assert_eq!(
            read(sys, 0x4002_0058) & 0xfff0,
            0x3090,
            "{id} SPI TX DMA channel 5 mode"
        );
        0x4002_0060 // DMA1 channel 5 CPAR
    };
    assert_eq!(read(sys, target), 0x4000_380c, "{id} DMA feeds SPI2 data");
    enabled_irq(sys, 15, 0x20);
}
