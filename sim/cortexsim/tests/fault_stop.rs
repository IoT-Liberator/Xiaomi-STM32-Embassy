//! Faults and panics around the healthy mark. The transfer boards
//! recover through backup registers. The 3H slot cases also inspect retained
//! RAM, the fault log, timer writes and a synthetic loader handoff.

mod harness;
#[path = "fault_stop/slot.rs"]
mod mb3;

crate::scenarios! { [meb1, mb5, vb4, za1] {
    transfer::a_hard_fault_stops_the_running_motor_before_and_after_the_mark,
    transfer::the_fault_handler_can_stop_the_motor_without_a_usable_stack,
    transfer::a_thread_panic_stops_the_motor_before_and_after_the_mark,
    transfer::a_motor_executor_panic_stops_the_motor_before_and_after_the_mark,
    transfer::a_motor_executor_stall_requests_reset_on_both_sides_of_the_mark,
    transfer::a_critical_section_stall_requests_reset_on_both_sides_of_the_mark,
    transfer::a_fault_behind_an_open_door_cannot_restore_a_damaged_start,
    transfer::an_unexpected_irq_stops_the_motor_before_and_after_the_healthy_mark,
} }

mod transfer {
    //! Four transfer images share this application path and use backup registers.
    use crate::harness::unit::{MiioLink, Transfer, Unit};

    use crate::harness::run_ends::End;

    pub fn an_unexpected_irq_stops_the_motor_before_and_after_the_healthy_mark() {
        check_stop(End::UnhandledIrq, "2");
    }

    pub fn a_hard_fault_stops_the_running_motor_before_and_after_the_mark() {
        check_stop(End::Fault, "2");
    }

    pub fn the_fault_handler_can_stop_the_motor_without_a_usable_stack() {
        check_stop(End::NoStackLeft, "2");
    }

    pub fn a_thread_panic_stops_the_motor_before_and_after_the_mark() {
        check_stop(End::Panic, "1");
    }

    pub fn a_motor_executor_panic_stops_the_motor_before_and_after_the_mark() {
        check_stop(End::SupervisorPanic, "1");
    }

    pub fn a_motor_executor_stall_requests_reset_on_both_sides_of_the_mark() {
        check_stop(End::SupervisorStall, "3");
    }

    pub fn a_critical_section_stall_requests_reset_on_both_sides_of_the_mark() {
        check_stop(End::SectionStall, "3");
    }

    /// After a panic with a damaged boot record, even a closed contact
    /// and a watchdog interval cannot restore motor demand.
    pub fn a_fault_behind_an_open_door_cannot_restore_a_damaged_start() {
        let mut u = Unit::running();
        u.damage_attempt_record();
        u.door(true);
        u.run(10);
        assert_eq!(u.clock(), 0);
        let runs = u.transfer().fan.borrow().run_episodes;
        u.end(End::Panic);
        u.run(50);
        u.door(false);
        u.run(4000);
        assert_eq!(u.clock(), 0);
        assert_eq!(u.transfer().fan.borrow().run_episodes, runs);
        assert_eq!(u.failed_starts(), None);
        assert_eq!(u.resets(), 0, "a damaged counter must halt");
    }

    fn check_stop(fault: End, expected_reason: &str) {
        let mut healthy = Unit::running();
        let mut starting = Unit::fresh();
        // Reboot with saved demand so the fan runs before the first healthy mark.
        starting.transfer().ee.borrow_mut().memory = healthy.transfer().ee.borrow().memory.clone();
        starting.run(2000);
        for (u, attempts) in [(&mut starting, 1), (&mut healthy, 0)] {
            assert_eq!(u.failed_starts(), Some(attempts), "wrong injection phase");
            assert!(u.clock() > 0, "motor was not running");
            assert_eq!(u.resets(), 0);
            let Transfer(sim) = &u.board else {
                unreachable!()
            };
            let fan = sim.timer();
            let sys = sim.b.mcu.sys.clone();
            // The reset would also stop the timer. Require a software
            // stop from the handler before the application starts over.
            sys.watch_writes(Some((fan, fan + 4)));
            u.end(fault);
            // The motor deadline is 20 ms from the last completed feed.
            // Panics and exceptions must stop immediately.
            u.run(match fault {
                End::SupervisorStall | End::SectionStall => 21,
                _ => 1,
            });
            assert_eq!(u.clock(), 0, "{fault:?} did not stop the fan");
            assert!(
                sys.take_watched_writes()
                    .iter()
                    .any(|w| w.1 == fan && w.2 & 1 == 0),
                "no fan timer stop before reset"
            );
            assert_eq!(u.resets(), 1, "no reset after fault");
            assert_eq!(u.transfer().reset_log[0].1, "SYSRESETREQ");
            u.run(300);
            assert_eq!(u.failed_starts(), Some(attempts + 1), "wrong restart count");
            u.run(5000);
            let last = u.get(91, 7);
            let fields: Vec<_> = last.trim_matches('"').split(',').collect();
            assert_eq!(
                (fields[0], fields[2]),
                ("1", expected_reason),
                "last stop {last}"
            );
            assert_eq!(u.resets(), 1);
        }
    }
}
