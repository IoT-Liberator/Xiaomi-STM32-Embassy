//! Unexpected interrupts around the healthy mark. The transfer boards
//! recover through backup registers. The 3H slot cases also inspect retained
//! RAM, the fault log, timer writes and a synthetic loader handoff.

mod harness;
#[path = "fault_stop/slot.rs"]
mod mb3;

crate::scenarios! { [meb1, mb5, vb4, za1] {
    transfer::an_unexpected_irq_stops_the_motor_before_and_after_the_healthy_mark,
} }

mod transfer {
    //! Four transfer images share this application path and use backup registers.
    use crate::harness::unit::{MiioLink, Transfer, Unit};

    /// The window watchdog line (IRQ 0) has no application handler on
    /// any of these boards. Pend it through the NVIC, leaving the CPU to
    /// dispatch it through the active vector table.
    pub fn an_unexpected_irq_stops_the_motor_before_and_after_the_healthy_mark() {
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
            assert_eq!(sys.p.probe_read(&sys, 0xe000_e100, 4) & 1, 0);
            sys.p.probe_write(&sys, 0xe000_e200, 4, 1);
            sys.p.probe_write(&sys, 0xe000_e100, 4, 1);
            u.run(1);
            assert_eq!(u.clock(), 0, "IRQ did not stop the fan");
            assert!(
                sys.take_watched_writes()
                    .iter()
                    .any(|w| w.1 == fan && w.2 & 1 == 0),
                "no fan timer stop before reset"
            );
            assert_eq!(u.resets(), 1);
            assert_eq!(u.transfer().reset_log[0].1, "SYSRESETREQ");
            u.run(300);
            assert_eq!(u.failed_starts(), Some(attempts + 1), "wrong restart count");
            u.run(5000);
            let last = u.get(91, 7);
            let fields: Vec<_> = last.trim_matches('"').split(',').collect();
            assert_eq!((fields[0], fields[2]), ("1", "2"), "last stop {last}");
            assert_eq!(u.resets(), 1);
        }
    }
}
