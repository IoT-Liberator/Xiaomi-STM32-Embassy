//! Reset behavior across the transfer targets. A synthetic loader overwrites
//! application RAM before entry. The count survives in backup registers.
//! For inherited clocks and interrupts see startup.rs. No factory loader runs here.

mod harness;

use cortexsim_purifier::board::AfterReset;
use cortexsim_purifier::product::ProductOptions;
use harness::{
    image::{reference_board_id, transfer_with_tag},
    profile,
    sim::{MiioLink, TransferSim},
};

fn start(f: impl FnOnce(&mut ProductOptions)) -> TransferSim {
    transfer_with_tag(reference_board_id(), |o| {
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
        let [high, low] = profile::attempt_registers(self.id).map(|at| self.reg(at));
        high << 16 | low
    }
    /// Put a loader in front that uses all of RAM and then starts the
    /// application. It leaves the reset flags alone.
    fn busy_loader(&mut self) {
        const AT: u32 = 0x0800_0100;
        let vectors = self.b.start;
        let entry = self.word(vectors + 4);
        let stack_top = self.word(vectors);
        let code: [u16; 8] = [
            0x4803, 0x4904, 0x4A04, 0x4B05, 0xC004, 0x4288, 0xD1FC, 0x4718,
        ];
        let mut image: Vec<u8> = code.iter().flat_map(|h| h.to_le_bytes()).collect();
        for w in [0x2000_0000, stack_top, 0xAAAA_AAAA, entry] {
            image.extend(u32::to_le_bytes(w));
        }
        self.b.mcu.load(&image, AT);
        self.b.mcu.load(&(AT | 1).to_le_bytes(), vectors + 4);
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
}

mod health {
    use super::*;

    pub fn marks_a_good_start() {
        let mut s = plain();
        s.run(1500);
        assert_eq!(s.record(), count(1), "not healthy yet");
        s.run(5000);
        assert_eq!(s.record(), count(0));
        s.run(10_000);
        assert!(s.resets().is_empty());
    }

    /// NRST preserves the backup domain. A bad complement or signature
    /// must not be mistaken for three failed boots and lock out the image.
    pub fn a_damaged_attempt_record_is_a_fresh_start() {
        let mut s = plain();
        s.run(6500);
        let sys = s.b.mcu.sys.clone();
        let [high, low] = profile::attempt_registers(s.id);
        for damaged in [count(3) ^ 1, count(3) ^ (1 << 16)] {
            assert_eq!(s.record(), count(0));
            sys.p.probe_write(&sys, high, 4, damaged >> 16);
            sys.p.probe_write(&sys, low, 4, damaged & 0xffff);
            assert_eq!(s.record(), damaged);
            s.b.pin_reset();
            s.run(1500);
            assert_eq!(s.record(), count(1));
            s.run(5000);
            assert_eq!(s.record(), count(0));
        }
        s.fan_on();
        assert_eq!(s.resets(), ["NRST", "NRST"]);
    }

    pub fn resets_after_a_fault_before_the_mark() {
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
    pub fn starts_again_after_late_stops_but_not_for_ever() {
        for hang in [false, true] {
            let mut s = plain();
            s.busy_loader();
            s.run(8000);
            s.fan_on();
            let ids = profile::expected(s.id).ids();
            for ((service, property), value) in [(ids.mode, 2), (ids.favorite, 9)] {
                s.send(&format!("{service} {property} {value}"));
            }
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

    pub fn ends_a_hang_before_and_after_its_healthy_mark() {
        // Before the mark: a counted start, and another one.
        let mut s = plain();
        s.run(2000);
        s.hang_thread();
        s.run(3500);
        assert_eq!(s.resets(), [profile::watchdog(s.id)]);
        assert_eq!(s.record(), count(2));
        // Also in the first instructions, while drivers start and while the
        // settings are read.
        for ms in [5, 60, 200, 900] {
            let mut s = plain();
            s.run(ms);
            s.hang_thread();
            s.run(3500);
            assert_eq!(s.resets()[0], profile::watchdog(s.id), "hang at {ms} ms");
            assert_eq!(s.resets().len(), 1);
            assert_eq!(s.record(), count(2));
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
            assert_eq!(s.resets(), [profile::watchdog(s.id)]);
        }
        let mut s = plain();
        s.run(8000);
        s.fan_on();
        s.hang_thread();
        s.run(10_200);
        assert_eq!(s.b.host.lines_since("model", 0).len(), 2, "started again");
    }

    /// No EEPROM and no reader answer, so every transfer of the start fails.
    pub fn starts_with_a_dead_bus() {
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
    pub fn counts_failed_starts_behind_a_loader_that_uses_all_ram() {
        let mut s = plain();
        s.busy_loader();
        for _ in 0..3 {
            s.run(1500);
            s.fault();
            s.run(100);
        }
        s.run(500);
        assert_eq!(s.resets().len(), 4);
        assert_eq!(
            s.word(profile::page_mark(s.id).0),
            0xFFFF_FF01,
            "handed over"
        );
    }

    pub fn silent_radio_allows_a_healthy_boot_but_a_fault_still_resets() {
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
}

mod wifi_supply {
    use super::*;

    /// PC8, most likely the supply of the Wi-Fi module, stays high from a loader
    /// that drives it to the running application.
    pub fn keeps_the_wifi_module_on_through_its_start() {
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
}

mod attempts {
    crate::scenarios! { [meb1, mb5, vb4, za1] {
        health::marks_a_good_start,
        health::a_damaged_attempt_record_is_a_fresh_start,
        health::resets_after_a_fault_before_the_mark,
        health::starts_again_after_late_stops_but_not_for_ever,
        health::ends_a_hang_before_and_after_its_healthy_mark,
        health::starts_with_a_dead_bus,
        health::silent_radio_allows_a_healthy_boot_but_a_fault_still_resets,
    } }
}

mod handover {
    // Elite receives an image in the application and has no flash page mark.
    crate::scenarios! { [mb5, vb4, za1] {
        health::counts_failed_starts_behind_a_loader_that_uses_all_ram,
    } }
}

crate::scenarios! { [vb4] {
    wifi_supply::keeps_the_wifi_module_on_through_its_start,
} }
