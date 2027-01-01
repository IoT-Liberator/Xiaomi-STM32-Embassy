//! Indicator and buzzer readbacks. Keep timer dividers and channel enables
//! independent of the board declaration. Include the two pads deliberately
//! left at alternate function with the compare output disabled.

use super::{read, System, TIM2, TIM3};
use crate::harness::unit::{MiioLink, Unit};

const CCER: u32 = 0x20;
const CCR1: u32 = 0x34;
const ENABLE_AND_POLARITY: u32 = 0x3333;

// Physical pads by one-based channel number.
type Pads = &'static [(u32, &'static str)];
// Timer base, prescaler, reload, enabled channels and physical pads.
type Indicators = (u32, u32, u32, u32, Pads);

fn indicators(id: &str) -> Vec<Indicators> {
    match id {
        "mb3" => {
            let (psc, arr) = match firmware_scenarios::clock_trial::selected().mhz {
                48 => (7, 599),
                56 => (7, 699),
                96 => (14, 639),
                _ => unreachable!(),
            };
            vec![
                (TIM3, psc, arr, 0x100, &[(3, "PB0")]),
                (0x4000_1c00, psc, arr, 1, &[(1, "PA6")]),
                (0x4000_2000, psc, arr, 1, &[(1, "PA7")]),
            ]
        }
        "meb1" => vec![
            (0x4001_0000, 719, 999, 0x10, &[(2, "PA9")]),
            (0x4001_0400, 719, 999, 0x110, &[(2, "PC7"), (3, "PC8")]),
            (TIM2, 359, 999, 0x101, &[(1, "PA15"), (3, "PB10")]),
        ],
        "mb5" => vec![(TIM3, 71, 999, 0x101, &[(1, "PA6"), (2, "PA7"), (3, "PB0")])],
        "vb4" => vec![(
            0x4001_2c00,
            71,
            999,
            0x1100,
            &[(2, "PA9"), (3, "PA10"), (4, "PA11")],
        )],
        "za1" => vec![(
            TIM3,
            119,
            999,
            0x1111,
            &[(1, "PA6"), (2, "PA7"), (3, "PB0"), (4, "PB1")],
        )],
        _ => panic!("missing indicator fixture for {id}"),
    }
}

// Buzzer pitch changes during operation, so only its tick and channel are fixed.
fn buzzer(id: &str) -> (u32, u32, u32, Pads) {
    match id {
        "mb3" => (0x4001_0400, 0, 0x100, &[(3, "PC8")]),
        "meb1" => (0x4000_2000, 71, 0x1, &[(1, "PA7")]),
        "mb5" => (0x4001_3400, 71, 0x100, &[(3, "PC8")]),
        "vb4" => (0x4001_3400, 71, 0x1000, &[(4, "PC9")]),
        "za1" => (0x4001_3400, 119, 0x100, &[(3, "PC8")]),
        _ => panic!("missing buzzer fixture for {id}"),
    }
}

pub(super) fn assert_running(id: &str, sys: &System) {
    for (timer, prescaler, reload, channels, _) in indicators(id) {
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
            read(sys, timer + CCER) & ENABLE_AND_POLARITY,
            channels,
            "{id} indicator timer {timer:#x} CCER"
        );
    }
    let (timer, prescaler, channel, _) = buzzer(id);
    assert_eq!(read(sys, timer) & 1, 0, "{id} idle buzzer counter stopped");
    assert_eq!(
        read(sys, timer + CCER) & ENABLE_AND_POLARITY,
        channel,
        "{id} buzzer channel"
    );
    assert_eq!(read(sys, timer + 0x28), prescaler, "{id} buzzer PSC");
}

/// A synthetic predecessor leaves enabled, inverted outputs and a nonzero
/// compare. Real loader state is unknown.
fn leave_active(sys: &System, timer: u32, pads: Pads) {
    let write = |address, value| sys.p.write(sys, address, 4, value);
    write(timer + 0x2c, 999);
    let mut ccer = 0;
    for &(channel, _) in pads {
        let ccr = timer + CCR1 + 4 * (channel - 1);
        write(ccr, 211);
        assert_eq!(read(sys, ccr), 211);
        ccer |= 3 << (4 * (channel - 1));
    }
    write(timer + CCER, ccer);
    assert_eq!(read(sys, timer + CCER), ccer);
    write(timer, 1);
    assert_eq!(read(sys, timer) & 1, 1);
}

// Use the first timer mux selection, including on PA15 where MODER can
// already be alternate at reset for JTAG. GPIO mode alone cannot identify PWM.
fn selects_timer(f4: bool, timer: u32, pad: &str, address: u32, value: u32) -> bool {
    let port = u32::from(pad.as_bytes()[1] - b'A') * 0x400;
    let pin: u32 = pad[2..].parse().unwrap();
    let (base, code) = if f4 {
        let af = match timer {
            0x4001_0000 | TIM2 => 1,
            TIM3 => 2,
            0x4001_0400 => 3,
            0x4000_1c00 | 0x4000_2000 => 9,
            _ => panic!("missing PWM mux for {timer:#x}"),
        };
        (0x4002_0020, af)
    } else {
        (0x4001_0800, 10)
    };
    address == base + port + (pin / 8) * 4 && value >> (4 * (pin % 8)) & 15 == code
}

fn check_handoff(mut unit: Unit, banks: &[(u32, u32, Pads)]) {
    let id = unit.id;
    let sys = unit.board.b.mcu.sys.clone();
    let f4 = matches!(id, "mb3" | "meb1");
    let enable = |reg, mask| sys.p.write(&sys, reg, 4, read(&sys, reg) | mask);
    if f4 {
        enable(0x4002_3840, 0x183); // TIM2, TIM3, TIM13, TIM14
        enable(0x4002_3844, 3); // TIM1, TIM8
    } else {
        enable(0x4002_101c, 2); // TIM3
        enable(0x4002_1018, (1 << 11) | (1 << 13)); // TIM1, TIM8
    }
    for &(timer, _, pads) in banks {
        leave_active(&sys, timer, pads);
    }
    sys.watch_writes(Some((0x4000_0000, 0x4002_4000)));
    unit.run(15);
    assert_eq!(unit.resets(), 0);
    let writes = sys.take_watched_writes();
    for &(timer, channels, pads) in banks {
        for &(channel, pad) in pads {
            let connected = writes
                .iter()
                .position(|&(_, a, v)| selects_timer(f4, timer, pad, a, v))
                .unwrap_or_else(|| panic!("{id} {pad}: PWM pad never connected"));
            let before = |offset| {
                writes[..connected]
                    .iter()
                    .rev()
                    .find(|&&(_, addr, _)| addr == timer + offset)
                    .map(|w| w.2)
            };
            assert_eq!(
                before(CCER).map(|v| v & ENABLE_AND_POLARITY),
                Some(channels),
                "{id} {pad}: all enables and polarities before AF"
            );
            if channels & (1 << (4 * (channel - 1))) != 0 {
                let mode = before(0x18 + 4 * ((channel - 1) / 2));
                assert_eq!(
                    mode.map(|v| v >> (8 * ((channel - 1) % 2)) & 0x7b),
                    Some(0x60),
                    "{id} {pad}: PWM mode 1 without preload before AF"
                );
                assert_eq!(
                    before(CCR1 + 4 * (channel - 1)),
                    Some(0),
                    "{id} {pad}: zero duty before AF"
                );
            }
        }
        assert_eq!(
            read(&sys, timer + CCER) & ENABLE_AND_POLARITY,
            channels,
            "{id} {timer:#x}: inherited polarity"
        );
    }
}

#[test]
fn indicators_are_dark_before_pad_connection() {
    let unit = Unit::startup();
    let banks = indicators(unit.id)
        .into_iter()
        .map(|(timer, _, _, channels, pads)| (timer, channels, pads))
        .collect::<Vec<_>>();
    check_handoff(unit, &banks);
}

#[test]
fn buzzer_is_silent_before_pad_connection() {
    let unit = Unit::startup();
    let sys = unit.board.b.mcu.sys.clone();
    let (timer, _, channels, pads) = buzzer(unit.id);
    check_handoff(unit, &[(timer, channels, pads)]);
    assert_eq!(read(&sys, timer) & 1, 0, "counter still running at startup");
    assert_eq!(
        read(&sys, timer + 0x0c) & 1,
        0,
        "unexpected update interrupt"
    );
}
