//! The 4 Pro behind a synthetic loader that uses all RAM. These cases
//! also cover the watchdog, the Wi-Fi supply and the panel tones. For
//! inherited clocks and interrupts see startup.rs. No original loader
//! runs here. After reset the CPU enters the application again.

mod harness;

use cortexsim_core::peripherals::nvic::irq::HARD_FAULT;
use cortexsim_purifier::board::AfterReset;
use cortexsim_purifier::product::ProductOptions;
use harness::{
    image::transfer_with_tag,
    sim::{MiioLink, TransferSim},
};

/// The record of failed starts: backup data registers 9 and 10.
const RECORD: [u32; 2] = [0x4000_6C24, 0x4000_6C28];
const PAGE: u32 = 0x0800_7800;

fn start(f: impl FnOnce(&mut ProductOptions)) -> TransferSim {
    transfer_with_tag("vb4", |o| {
        o.after_reset = AfterReset::Boot;
        f(o);
    })
}
fn plain() -> TransferSim {
    start(|_| {})
}

fn count(n: u8) -> u32 {
    0xB07A << 16 | u32::from(n) << 8 | u32::from(!n)
}

impl TransferSim {
    fn record(&self) -> u32 {
        let [high, low] = RECORD.map(|at| self.reg(at));
        high << 16 | low
    }
    /// Put a loader in front that uses all of RAM and then starts the
    /// application. It leaves the reset flags alone.
    fn busy_loader(&mut self) {
        const AT: u32 = 0x0800_0100;
        let entry = self.word(0x0800_8004);
        let code: [u16; 8] = [
            0x4803, 0x4904, 0x4A04, 0x4B05, 0xC004, 0x4288, 0xD1FC, 0x4718,
        ];
        let mut image: Vec<u8> = code.iter().flat_map(|h| h.to_le_bytes()).collect();
        for w in [0x2000_0000, 0x2000_C000, 0xAAAA_AAAA, entry] {
            image.extend(u32::to_le_bytes(w));
        }
        self.b.mcu.load(&image, AT);
        self.b.mcu.load(&(AT | 1).to_le_bytes(), 0x0800_8004);
    }
    /// Without a look at the answer.
    fn send(&mut self, what: &str) {
        self.b
            .host
            .queue
            .push_back(format!("down set_properties {what}"));
        self.run(500);
    }
    fn fan_on(&mut self) {
        self.send("2 1 true");
        self.run(1500);
        assert!(self.clock() > 100, "fan clock {}", self.clock());
    }
    /// A hang of the main program must leave the motor executor runnable.
    /// A stalled interrupt or BASEPRI section trips the 20 ms deadline instead
    /// (main_loop_timing.rs). Keep the startup PRIMASK as found.
    fn hang_thread(&mut self) {
        let thread = |s: &Self| {
            let cpu = &s.b.mcu.cpu;
            cpu.ipsr & 0x1ff == 0 && cpu.regs.basepri == 0 && cpu.it_n == 0
        };
        let start = self.b.mcu.ns();
        while !thread(self) {
            let now = self.b.mcu.ns();
            assert!(
                now - start < 20_000_000,
                "no thread-mode injection point before deadline"
            );
            self.b.run_until_ns(now + 500);
        }
        self.hang();
        self.b.mcu.cpu.sleeping = false;
        self.b.mcu.sys.cpu_sleeping.set(false);
    }
    /// Enter the HardFault exception at the fault point. Replacing only the PC
    /// would leave the interrupted instruction's IT state and stack selection active.
    fn fault(&mut self) {
        let mcu = &mut self.b.mcu;
        mcu.cpu.raise_sync(&mcu.sys, &mut mcu.mem, HARD_FAULT);
    }
}

mod vb4 {
    use super::*;

    #[test]
    fn marks_a_good_start() {
        let mut s = plain();
        s.run(1500);
        assert_eq!(s.record(), count(1), "not healthy yet");
        s.run(5000);
        assert_eq!(s.record(), count(0));
        s.run(10_000);
        assert!(s.resets().is_empty());
    }

    #[test]
    fn resets_after_a_fault_before_the_mark() {
        let mut s = plain();
        s.run(1500);
        s.fault();
        s.run(100);
        assert_eq!(s.resets(), ["SYSRESETREQ"]);
        assert_eq!(s.record(), count(2));
        // The next start is a good one.
        s.run(8000);
        assert_eq!(s.record(), count(0));
    }

    /// A fault or a hang of a healthy application, behind a loader that uses all of RAM: the
    /// same mode again, twice. The third one stays stopped.
    #[test]
    fn starts_again_after_late_stops_but_not_for_ever() {
        for hang in [false, true] {
            let mut s = plain();
            s.busy_loader();
            s.run(8000);
            s.fan_on();
            s.send("2 4 2");
            s.send("9 5 9");
            s.run(2000);
            let clock = s.clock();
            for n in 1..=3 {
                assert_eq!(s.record(), count(0));
                if hang {
                    s.hang_thread()
                } else {
                    s.fault()
                }
                // The watchdog ends a thread-mode hang. A fault stops the fan immediately.
                for _ in 0..400 {
                    s.run(10);
                    if s.clock() == 0 {
                        break;
                    }
                }
                assert_eq!(s.clock(), 0, "the fan stops first");
                s.run(12_000);
                assert_eq!(s.resets().len(), n);
                let after = if n < 3 { clock } else { 0 };
                assert_eq!(s.clock(), after, "stop {n}, hang {hang}");
            }
            s.run(30_000);
            assert_eq!((s.clock(), s.resets().len()), (0, 3), "until a power cycle");
        }
    }

    #[test]
    fn ends_a_hang_before_and_after_its_healthy_mark() {
        // Before the mark: a counted start, and another one.
        let mut s = plain();
        s.run(2000);
        s.hang_thread();
        s.run(3500);
        assert_eq!(s.resets(), ["FWDGT"]);
        assert_eq!(s.record(), count(2));
        // Also in the first instructions, while drivers start and while the
        // settings are read.
        for ms in [5, 60, 200, 900] {
            let mut s = plain();
            s.run(ms);
            s.hang_thread();
            s.run(3500);
            assert_eq!(s.resets()[0], "FWDGT", "hang at {ms} ms");
            assert_eq!(s.resets().len(), 1);
            assert_eq!(s.record() >> 8 & 0xFF, 2);
        }
        // The hardware gate stops the clock if the supervisor also hangs.
        for masked in [false, true] {
            let mut s = plain();
            s.run(8000);
            s.fan_on();
            s.hang_thread();
            s.b.mcu.cpu.regs.primask = u32::from(masked);
            s.run(200);
            assert_eq!(s.clock() == 0, masked);
            s.run(10_000);
            assert_eq!(s.resets(), ["FWDGT"]);
        }
        let mut s = plain();
        s.run(8000);
        s.fan_on();
        s.hang_thread();
        s.run(10_200);
        assert_eq!(s.b.host.lines_since("model", 0).len(), 2, "started again");
    }

    /// No EEPROM and no reader answer, so every transfer of the start fails.
    #[test]
    fn starts_with_a_dead_bus() {
        let mut s = start(|o| o.reader = false);
        s.b.mcu
            .sys
            .p
            .f4
            .i2c_devs
            .borrow_mut()
            .iter_mut()
            .for_each(Vec::clear);
        s.run(12_000);
        assert!(s.resets().is_empty(), "{:?}", s.resets());
        assert_eq!(s.record(), count(0));
    }

    /// What the loader does with RAM is unknown: the count must not depend on it.
    #[test]
    fn counts_failed_starts_behind_a_loader_that_uses_all_ram() {
        let mut s = plain();
        s.busy_loader();
        for _ in 0..3 {
            s.run(1500);
            s.fault();
            s.run(100);
        }
        s.run(500);
        assert_eq!(s.resets().len(), 4);
        assert_eq!(s.word(PAGE), 0xFFFF_FF01, "handed over");
    }

    /// PC8, most likely the supply of the Wi-Fi module, stays high from a loader
    /// that drives it to the running application.
    #[test]
    fn keeps_the_wifi_module_on_through_its_start() {
        let mut s = plain();
        let sys = s.b.mcu.sys.clone();
        let w = |a: u32, v: u32| sys.p.write(&sys, a, 4, v);
        w(0x4002_1018, 1 << 4);
        w(0x4001_1010, 1 << 8);
        w(0x4001_1004, 0x4444_4443);
        assert!(sys.p.f4.level(2, 8));
        for us in (0..300_000).step_by(20) {
            s.b.run_until_ns(us * 1000);
            assert!(sys.p.f4.level(2, 8), "low at {us} us");
        }
    }

    #[test]
    fn silent_radio_allows_a_healthy_boot_but_a_fault_still_resets() {
        let mut s = start(|o| o.host_step_ms = 0);
        s.run(1500);
        assert_eq!(s.record(), count(1));
        s.run(57_500);
        assert_eq!(s.record(), count(0));
        assert!(s.resets().is_empty());
        s.run(2500);
        assert_eq!(s.record(), count(0));
        assert!(s.resets().is_empty());
        s.fault();
        s.run(100);
        assert_eq!(s.resets(), ["SYSRESETREQ"]);
    }

    #[test]
    fn plays_its_chimes_and_the_shared_acknowledgement() {
        let mut s = plain();
        /// The notes heard since `from` (ps): whole Hz and ms.
        fn heard(s: &TransferSim, from: u64) -> Vec<(u32, u32)> {
            let b = s.b.buzzer.borrow();
            let end = s.b.now_ps();
            // The same note again is only the simulator's bookkeeping.
            let mut out: Vec<(u32, u64)> = Vec::new();
            for (i, (t, w)) in b.history.iter().enumerate().filter(|(_, h)| h.0 >= from) {
                let until = b.history.get(i + 1).map_or(end, |n| n.0);
                let hz = if (0.01..0.99).contains(&w.duty()) {
                    w.freq_hz().round() as u32
                } else {
                    0
                };
                match out.last_mut() {
                    Some(n) if n.0 == hz => n.1 += until - t,
                    _ => out.push((hz, until - t)),
                }
            }
            // The registers of a new note are written one after the other.
            out.retain(|n| n.1 > 1_000_000_000);
            // Up to the last sound.
            while out.last().is_some_and(|n| n.0 == 0) {
                out.pop();
            }
            out.iter()
                .map(|n| (n.0, (n.1 as f64 / 1e9).round() as u32))
                .collect()
        }
        #[track_caller]
        fn expect(s: &mut TransferSim, what: &str, notes: &[(u32, u32)]) {
            let from = s.b.now_ps();
            if !what.is_empty() {
                s.b.host
                    .queue
                    .push_back(format!("down set_properties {what}"));
            }
            s.run(2000);
            let got = heard(s, from);
            assert_eq!(got.len(), notes.len(), "{what}: {got:?}");
            for (g, n) in got.iter().zip(notes) {
                assert!(
                    g.0.abs_diff(n.0) <= n.0 / 200 && g.1.abs_diff(n.1) <= 2,
                    "{what}: {got:?}"
                );
            }
        }
        let down = [(1568, 122), (1760, 122), (1976, 122)];
        s.run(3000);
        assert_eq!(
            heard(&s, 0).iter().filter(|n| n.0 > 0).count(),
            3,
            "started switched off"
        );
        expect(
            &mut s,
            "2 1 true",
            &[
                (1318, 153),
                (1568, 153),
                (2093, 153),
                (1976, 153),
                (0, 153),
                (1568, 153),
            ],
        );
        expect(&mut s, "2 4 1", &[(2445, 100)]);
        expect(&mut s, "2 4 1", &[]);
        let lock = [(1976, 61), (0, 61), (1976, 61), (0, 61), (1976, 61)];
        expect(&mut s, "8 1 true", &lock);
        expect(&mut s, "2 1 false", &down);
        s.b.set_guard(true);
        expect(&mut s, "", &down);
        s.b.set_guard(false);
        expect(&mut s, "", &[(1318, 122), (1046, 122)]);
        // Muted, all but the lock.
        expect(&mut s, "6 1 false", &[]);
        expect(&mut s, "2 1 true", &[]);
        expect(&mut s, "8 1 false", &lock);
        // A fault is silent too.
        s.send("6 1 true");
        s.b.host
            .queue
            .push_back("down set_properties 2 1 false".into());
        let mut waited = 0;
        while !s.b.buzzer.borrow().toggling() {
            assert!(waited < 500, "no tone");
            s.run(10);
            waited += 10;
        }
        s.fault();
        s.run(5);
        assert!(!s.b.buzzer.borrow().toggling());
    }
}
