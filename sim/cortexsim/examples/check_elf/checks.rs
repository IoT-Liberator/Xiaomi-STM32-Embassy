//! Inspect post-init state and exercise the real drive and interrupt routines.
//! Electrical settings come from profile.rs. UART roles use wiring_reference.rs.
use super::{machine::Probe, profile::*};
use firmware_scenarios::wiring_reference::{uart_pads, UartMux};
use std::collections::HashMap;

const DRIVE: &str = "<purifier_boards::resources::motor::Motor>::drive";
const FEED: &str = "<purifier_boards::resources::motor::Motor>::feed";
const EVENTS: &str = "purifier_boards::drivers::contacts::EVENTS";

impl Probe {
    fn pin_mode(&self, port: u32, i: u32) -> PinMode {
        use PinMode::*;
        if !self.profile.f4() {
            return Nibble(self.rd(port + 4 * (i / 8)) >> (4 * (i % 8)) & 15);
        }
        let pull = self.rd(port + 12) >> (i * 2) & 3;
        let speed = self.rd(port + 8) >> (i * 2) & 3;
        let output = self.rd(port + 4) >> i & 1;
        match self.rd(port) >> (i * 2) & 3 {
            0 => Input(pull, speed, output),
            1 => Output(pull, speed, output),
            2 => {
                let af = self.rd(port + 32 + 4 * (i / 8)) >> (4 * (i % 8)) & 15;
                Alternate(af, pull, speed, output)
            }
            _ => panic!("unexpected analog pin {port:#x}.{i}"),
        }
    }

    pub fn pins(&self) {
        let p = self.profile;
        let mut sampled = HashMap::new();
        let latch = if p.f4() { 20 } else { 12 };
        for (mode, group) in p.pins {
            for name in group.split_whitespace() {
                let (port, i) = p.pin(name);
                let observed = self.pin_mode(port, i);
                assert_eq!(&observed, mode, "{} {name}", p.id);
                let high = self.rd(port + latch) & (1 << i) != 0;
                assert_eq!(
                    high,
                    p.high.split_whitespace().any(|s| s == name),
                    "{} {name} latch",
                    p.id
                );
                sampled.insert((port, i), observed);
            }
        }
        assert_eq!(sampled.len(), p.pin_count);

        // Bind the existing electrical readbacks to their independent UART roles.
        // F1 AFIO remapping is checked with the other muxes in divisors().
        for (role, route) in ["radio", "particles", "controls"]
            .into_iter()
            .zip(uart_pads(p.id))
        {
            let Some(route) = route else { continue };
            let mode =
                |(port, pad)| sampled.get(&(p.gpio() + u32::from(port) * 0x400, u32::from(pad)));
            let tx = mode(route.wires.tx);
            let rx = mode(route.wires.rx);
            let routed = match route.mux {
                UartMux::Alternate(af) => {
                    let alternate = |pin: Option<&PinMode>| matches!(pin, Some(PinMode::Alternate(actual, ..)) if *actual == af);
                    p.f4() && alternate(tx) && alternate(rx)
                }
                UartMux::Fixed => {
                    !p.f4()
                        && matches!(tx, Some(PinMode::Nibble(n)) if n & 0b1100 == 0b1000 && n & 3 != 0)
                        && matches!(rx, Some(PinMode::Nibble(n)) if n & 3 == 0 && n & 0b1100 != 0)
                }
                UartMux::Unknown => false,
            };
            assert!(routed, "{} {role} UART pad mux: TX {tx:?}, RX {rx:?}", p.id);
        }
        let exticr = if p.f4() { 0x40013808 } else { 0x40010008 };
        for (i, want) in p.exticr.into_iter().enumerate() {
            assert_eq!(self.rd(exticr + 4 * i as u32), want, "EXTICR{i}");
        }
        let (fg, door, lid, key) = p.lines;
        let mask = (1 << fg) | (1 << door) | (1 << key) | lid.map_or(0, |i| 1 << i);
        assert_eq!(self.rd(p.exti()) & mask, mask, "masked input");
        self.trigger(key, p.key_rising, "key");
        for name in p.polled_keys {
            let (_, line) = p.pin(name);
            for (offset, register) in [(0, "IMR"), (8, "RTSR"), (12, "FTSR")] {
                assert_eq!(
                    self.rd(p.exti() + offset) & (1 << line),
                    0,
                    "polled key {name} has EXTI {register} enabled"
                );
            }
        }
    }

    fn trigger(&self, line: u32, rising: bool, role: &str) {
        let triggered = |offset| self.rd(self.profile.exti() + offset) & (1 << line) != 0;
        assert_eq!(triggered(8), rising, "{role} rising on EXTI{line}");
        assert_eq!(triggered(12), !rising, "{role} falling on EXTI{line}");
    }

    fn vector(&self, irq: u32, symbol: &str) {
        let handler = self.symbols[symbol];
        assert_ne!(handler, self.symbols["DefaultHandler"], "{symbol}");
        let vector = self.profile.vectors + 4 * (16 + irq);
        assert_eq!(self.rd(vector), handler | 1, "{symbol}");
    }

    pub fn divisors(&self) {
        let p = self.profile;
        match p.timebase {
            T2 => self.vector(28, "TIM2"),
            T5 => self.vector(50, "TIM5"),
            _ => unreachable!(),
        }
        self.vector(
            15,
            if p.f4() {
                "DMA1_STREAM4"
            } else {
                "DMA1_CHANNEL5"
            },
        );
        assert_eq!(self.rd(p.clock_config()), p.cfgr, "clock config");
        if p.f4() {
            assert_eq!(self.rd(p.rcc() + 4), p.pllcfgr, "PLL");
        } else {
            assert_eq!(self.rd(0x40010004), 0x02000000, "AFIO");
        }
        if p.high_drive {
            assert_eq!(self.rd(0x40007000) & 0x3c000, 0x3c000, "high drive");
        }
        assert_eq!(
            self.rd(p.timebase + 40),
            p.timer_mhz - 1,
            "timebase prescaler"
        );
        assert_ne!(self.rd(p.timebase) & 1, 0, "timebase stopped");
        assert_eq!(self.rd(0x40003800), p.spi2, "SPI2");

        for &(timer, hz) in p.indicator_hz {
            let divisor = (self.rd(timer + 40) + 1) * (self.rd(timer + 44) + 1);
            assert_eq!(self.rd(timer) & 1, 1, "indicator timer {timer:#x} stopped");
            assert_eq!(
                divisor * hz,
                p.timer_mhz * 1_000_000,
                "{hz} Hz indicator PWM at {timer:#x}"
            );
        }
        // The slow RC watchdog stays independent of PLL changes.
        assert_eq!(self.rd(0x4000_3004), 3, "watchdog prescaler");
        assert_eq!(
            self.rd(0x4000_3008),
            if p.f4() { 3000 } else { 3750 },
            "watchdog reload"
        );
        for &(uart, brr) in p.uart_brr {
            match uart {
                F4_U1 | U1 => self.vector(37, "USART1"),
                F4_U6 => self.vector(71, "USART6"),
                U2 => self.vector(38, "USART2"),
                U4 => self.vector(52, "UART4"),
                _ => unreachable!(),
            }
            assert_eq!(self.rd(uart + 12) & 12, 12, "TE and RE at {uart:#x}");
            assert_eq!(self.rd(uart + 8), brr, "baud rate at {uart:#x}");
            assert_ne!(self.rd(uart + 12) & 0x20, 0, "RXNE interrupt disabled");
        }
        for &(bus, want) in p.i2c {
            assert_eq!(
                [self.rd(bus + 4) & 63, self.rd(bus + 28), self.rd(bus + 32)],
                want,
                "I2C timing at {bus:#x}"
            );
        }
    }

    fn edge(&mut self, line: u32, other: u32) {
        let (irq, name) = match line {
            0 => (6, "EXTI0"),
            1 => (7, "EXTI1"),
            2 => (8, "EXTI2"),
            3 => (9, "EXTI3"),
            4 => (10, "EXTI4"),
            5..=9 => (23, "EXTI9_5"),
            10..=15 => (40, "EXTI15_10"),
            _ => unreachable!(),
        };
        self.vector(irq, name);
        let pending = self.profile.exti() + 20;
        let edges = (1 << line) | other;
        // Deliver an unrelated vector at the same time. Its pending bit
        // belongs to another handler, even when both share EXTI_PR.
        let unrelated = if line == 0 { 1 << 4 } else { 1 };
        self.raise_edges(edges | unrelated);
        self.call(name, 0, 0);
        assert_eq!(self.rd(pending), unrelated, "EXTI acknowledgement");
    }

    fn check_stopped(&self, stopped: bool) {
        let f = &self.profile.fan;
        let counter = self.rd(f.timer) & 1;
        let output = self.rd(f.timer + 32) >> (4 * (f.channel - 1)) & 1;
        assert_eq!(counter, u32::from(!stopped), "fan counter");
        assert_eq!(output, u32::from(!stopped), "fan output");
    }

    fn speed(&mut self, rpm: u32) {
        let f = &self.profile.fan;
        let t = f.timer;
        assert_eq!(self.call(DRIVE, self.motor, rpm), rpm, "applied speed");
        let ticks = (f.ticks)(rpm);
        let compare = ticks / 2 - u32::from(f.subtract_compare);
        assert_eq!(
            [
                self.rd(t + 40),
                self.rd(t + 44),
                self.rd(t + 48 + 4 * f.channel)
            ],
            [f.prescaler, ticks - 1, compare],
            "PSC, ARR, CCR at {rpm} RPM"
        );
        self.check_stopped(false);
        let (reg, bit) = if f.channel == 2 {
            (0x18, 12)
        } else {
            (0x1c, 4)
        };
        assert_eq!(self.rd(t + reg) >> bit & 7, 6, "PWM1");
        assert_eq!(
            self.rd(t + 32) >> (4 * (f.channel - 1) + 1) & 1,
            u32::from(f.active_low),
            "polarity"
        );
    }

    pub fn motor(&mut self) {
        let p = self.profile;
        let (fg, door, lid, key) = p.lines;
        self.trigger(fg, p.fan.rising_feedback, "FG");
        self.check_stopped(true);
        self.call(FEED, self.motor, 0);
        assert_eq!(
            self.rd(p.fan.timer + 8) & 0x77,
            (p.fan.trigger << 4) | 5,
            "gate"
        );
        for &rpm in p.rpm {
            self.speed(rpm);
        }
        assert_eq!(self.call(DRIVE, self.motor, 0), 0);
        self.check_stopped(true);
        self.speed(900);

        // 225 feedback edges per second at 900 RPM. Pending keys sharing
        // EXTI9_5 must be acknowledged on the same pass.
        let other = if (5..=9).contains(&key) && (5..=9).contains(&fg) {
            1 << key
        } else {
            0
        };
        for _ in 0..225 {
            self.edge(fg, other);
        }
        // The atomic pulse total is the first word of the linked Events.
        assert_eq!(self.rd(self.symbols[EVENTS]), 225, "feedback edges");
        self.check_stopped(false);
        for line in [Some(door), lid].into_iter().flatten() {
            self.isolated(|probe| {
                probe.trigger(line, true, "contact");
                probe.edge(line, 0);
                probe.check_stopped(true);
                assert_eq!(
                    probe.call(DRIVE, probe.motor, 1400),
                    0,
                    "motion after EXTI stop"
                );
                probe.check_stopped(true);
            });
        }
        // On the 4 Pro the lid, tachometer and key share one vector.
        // Count the pulse even though the same interrupt must stop the fan.
        if let Some(line) = lid.filter(|line| (5..=9).contains(line)) {
            self.isolated(|probe| {
                probe.edge(line, (1 << fg) | other);
                probe.check_stopped(true);
                assert_eq!(
                    probe.rd(probe.symbols[EVENTS]),
                    226,
                    "simultaneous tach edge"
                );
                assert_eq!(probe.call(DRIVE, probe.motor, 1400), 0, "lid interlock");
            });
        }
        self.deadline();
    }

    fn deadline(&mut self) {
        let t = self.profile.deadline;
        let (irq, name) = if t == T3 { (29, "TIM3") } else { (30, "TIM4") };
        // 100 kHz one-pulse timer, 2000 counts to the 20 ms deadline.
        assert_eq!(self.rd(t + 40), self.profile.timer_mhz * 10 - 1);
        assert_eq!(self.rd(t + 44), 1999);
        assert_eq!(self.rd(t) & 9, 9);
        assert_eq!(self.rd(t + 12) & 3, 3);
        self.vector(irq, name);
        self.wr(t + 16, 1);
        self.wr(t, self.rd(t) & !1);
        self.expire(name);
        self.check_stopped(true);
    }
}
