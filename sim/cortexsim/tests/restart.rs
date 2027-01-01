//! A fault, panic or hang stops the fan. The first two resets restore the
//! saved mode unless a contact cancelled power (`restart/contact_stop.rs`)
//! or a stall latched. The third stop lasts until a power cycle. There is
//! no loader here. A reset enters the application directly.
//!
//! `fault_stop.rs` covers the stop itself, `transfer_boot.rs` the backup registers,
//! `update/handover.rs` and `update/page_mark.rs` the way into a loader, and
//! `main_loop_timing.rs` the effect of a stalled task on motor timing.

#[path = "restart/contact_stop.rs"]
mod contact_stop;
#[path = "restart/erased_settings.rs"]
mod erased_settings;
#[path = "restart/factory_reset.rs"]
mod factory_reset;
mod harness;
#[path = "restart/prefix_settings.rs"]
mod prefix_settings;
#[path = "restart/saved_settings.rs"]
mod saved_settings;

crate::scenarios! { [meb1, mb5, vb4, za1] {
    contact_stop::a_contact_edge_before_the_motor_tick_survives_reset,
    contact_stop::an_unwritable_eeprom_cannot_revive_a_cancelled_request,
    erased_settings::a_first_explicit_setting_survives_a_cold_boot,
    prefix_settings::unstable_reads_cannot_restore_an_unverified_power_request,
    prefix_settings::local_controls_and_contact_protection_survive_unreadable_storage,
    prefix_settings::repeated_confirmed_settings_do_not_rewrite_the_eeprom,
} }

mod storage_recovery {
    crate::scenarios! { [mb3] {
        prefix_settings::unstable_reads_cannot_restore_an_unverified_power_request,
        prefix_settings::local_controls_and_contact_protection_survive_unreadable_storage,
    } }
}

use harness::run_ends::End;
use harness::unit::{both, MiioLink, Slot, Transfer, Unit};

const ENDS: [End; 6] = [
    End::Fault,
    End::Panic,
    End::Hang,
    End::MaskedHang,
    End::Late,
    End::NoStackLeft,
];

/// Twice it starts again in its mode, the third time it stays stopped. Only a power
/// cycle ends that.
#[test]
fn the_unit_starts_again_twice_after_any_stop_and_stays_stopped_after_the_third() {
    std::thread::scope(|scope| {
        for how in ENDS {
            scope.spawn(move || {
                let mut u = Unit::running();
                let id = u.id;
                let clock = u.clock();
                for n in 1..=3 {
                    let mut stopped = u.end(how);
                    // The watchdog has 3 s, and the slow clock is not exact.
                    for _ in 0..450 {
                        u.run(10);
                        stopped |= u.clock() == 0;
                    }
                    assert!(stopped, "{id}, {how:?} {n}: the fan ran on");
                    u.run(12_000);
                    assert_eq!(u.resets(), n, "{id}, {how:?}: resets");
                    let expected = if n < 3 { clock } else { 0 };
                    assert_eq!(u.clock(), expected, "{id}, {how:?}: fan after stop {n}");
                }
                u.run(30_000);
                assert_eq!(
                    (u.clock(), u.resets()),
                    (0, 3),
                    "{id}, {how:?}: until a power cycle"
                );
                power_cycle(&mut u);
                u.run(12_000);
                assert_eq!(u.clock(), clock, "{id}, {how:?}: after a power cycle");
            });
        }
    });
}

/// The reset flags of a power-on. RAM and backup registers stay as they were, as if
/// something had kept them alive.
fn power_cycle(u: &mut Unit) {
    const POWER: u32 = 1 << 27 | 1 << 26;
    match &mut u.board {
        Slot(s) => {
            let table = s.b.boot_vtor;
            s.b.mcu.system_reset(POWER, Some(table));
        }
        Transfer(s) => {
            let table = s.b.start;
            s.b.mcu.system_reset(POWER, Some(table));
        }
    }
}

/// Ten good minutes, and the count begins again.
#[test]
fn the_unit_forgets_its_stops_after_ten_good_minutes() {
    let mut u = Unit::running();
    for n in 1..=4 {
        if n == 3 {
            u.run(605_000);
        }
        u.hang();
        u.run(16_000);
        assert_eq!(u.resets(), n);
        assert!(u.clock() > 0, "{}: stopped after {n}", u.id);
    }
}

/// A preempted critical section may own the diagnostic encoder. The first
/// fault still has to reach the next boot and the host on both record formats.
#[test]
fn a_hard_fault_in_a_critical_section_is_still_reported_as_a_fault() {
    let mut unit = Unit::running();
    let before = unit.resets();
    both!(unit, board => board.mcu.cpu.regs.basepri = 0x10);
    unit.end(End::Fault);
    unit.run(1);
    assert_eq!(unit.clock(), 0, "{}: drive still active", unit.id);
    unit.run(14_000);
    assert_eq!(
        unit.resets(),
        before + 1,
        "{}: missing or repeated reset",
        unit.id
    );
    let note = unit.get(91, 7);
    let fields = note.trim_matches('"').split(',').collect::<Vec<_>>();
    assert_eq!(fields.len(), 3, "{}: {note}", unit.id);
    assert_eq!((fields[0], fields[2]), ("1", "2"), "{}: {note}", unit.id);
}

/// `91:7` names the cause, the part that ran and the reason, on every model.
#[test]
fn service_91_tells_how_the_last_run_ended() {
    let mut u = Unit::fresh();
    u.run(1500);
    assert_eq!(u.get(91, 7), "\"0,0,0\"", "{}: at power-on", u.id);
    // Motor supervision preempts a hang in thread mode. The watchdog resets the unit.
    let hang = (End::Hang, "3", "0");
    for healthy in [true, false] {
        for (how, cause, why) in [
            (End::Fault, "1", "2"),
            (End::Panic, "1", "1"),
            hang,
            (End::MaskedHang, "3", "0"),
            (End::Late, "1", "3"),
        ] {
            let mut u = if healthy {
                Unit::running()
            } else {
                Unit::fresh()
            };
            if !healthy {
                u.run(1500);
            }
            u.end(how);
            u.run(14_000);
            let last = u.get(91, 7);
            let parts: Vec<&str> = last.trim_matches('"').split(',').collect();
            assert_eq!(
                (parts[0], parts[2]),
                (cause, why),
                "{} {how:?}, healthy {healthy}: {last}",
                u.id
            );
            assert!(
                parts[1]
                    .parse::<u8>()
                    .is_ok_and(|step| (1..=8).contains(&step)),
                "{last}"
            );
        }
    }
}

/// A motor fault is cleared at the panel only, so a restart keeps it.
#[test]
fn keeps_its_latched_motor_over_a_restart() {
    let mut u = Unit::running();
    both!(u, b => b.fan.borrow_mut().stalled = true);
    u.run(60_000);
    both!(u, b => b.fan.borrow_mut().stalled = false);
    assert_eq!(u.clock(), 0);
    u.hang();
    for _ in 0..200 {
        u.run(100);
        assert_eq!(u.clock(), 0, "the restart cleared the latch");
    }
    assert_eq!(u.resets(), 1);
    power_cycle(&mut u);
    u.run(12_000);
    assert!(u.clock() > 0, "a power cycle clears it");
}

mod mb3 {
    use super::*;

    #[test]
    fn a_sustained_opening_cancels_power_even_if_thread_mode_is_hung() {
        let mut u = Unit::running();
        u.hang();
        u.door(true);
        u.run(1500);
        assert_eq!(u.clock(), 0);
        let before = both!(u, b => b.fan.borrow().run_episodes);
        u.door(false);
        u.run(16_000);
        assert_eq!(u.resets(), 1);
        assert_eq!(
            both!(u, b => b.fan.borrow().run_episodes),
            before,
            "stale ON after watchdog"
        );
        assert_eq!(u.get(2, 2), "false");
        u.on();
        assert!(u.clock() > 0);
    }

    /// A debugger that halts the 3H's core stops the watchdog with it, like the timers of the
    /// supervisor.
    #[test]
    fn halts_its_watchdog_with_its_core() {
        let mut u = Unit::running();
        let Slot(s) = &mut u.board else {
            panic!("a scenario of the 3H")
        };
        const FREEZE: u32 = 0xE004_2008;
        const TIM2_TIM4_IWDG: u32 = 1 | 1 << 2 | 1 << 12;
        let sys = s.b.mcu.sys.clone();
        assert_eq!(
            sys.p.probe_read(&sys, FREEZE, 4) & TIM2_TIM4_IWDG,
            TIM2_TIM4_IWDG
        );
    }
}

/// The program before this one chose a clock for the RTC. That choice outlasts a reset, and
/// the failed starts are counted all the same.
#[test]
fn failed_starts_are_counted_with_a_clock_chosen_for_the_rtc() {
    for (name, bdcr) in [("chosen", 0x0200), ("running", 0x8200)] {
        let mut u = Unit::fresh();
        let id = u.id;
        // Clock and write access of the backup domain, and its control register.
        let (enable, control) = if matches!(id, "mb3" | "meb1") {
            (0x4002_3840, 0x4002_3870)
        } else {
            (0x4002_101C, 0x4002_1020)
        };
        let choose = |u: &mut Unit| {
            both!(u, b => {
                let sys = b.mcu.sys.clone();
                for (at, bits) in [(enable, 0x1800_0000), (0x4000_7000, 0x100)] {
                    let now = sys.p.read(&sys, at, 4);
                    sys.p.write(&sys, at, 4, now | bits);
                }
                sys.p.write(&sys, control, 4, bdcr);
            });
        };
        for failed in 1..=3 {
            choose(&mut u);
            // Behind the start of the HAL, before the healthy mark.
            u.run(1500);
            assert_eq!(
                u.failed_starts(),
                Some(failed),
                "{id}, {name}: the start is not counted"
            );
            // The fourth entry needs a simulated loader on 3H (see boot_attempt.rs).
            if failed < 3 {
                u.end(End::Fault);
                u.run(10);
            }
        }
    }
}
