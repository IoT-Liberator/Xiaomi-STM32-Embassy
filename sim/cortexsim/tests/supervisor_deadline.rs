//! Lose a timer interrupt with the fan running. The deadline interrupt
//! can still request a reset after a lost tick. When both are missing,
//! the hardware gate must act first. The 3H tests also trace TIM4 and TIM5.

mod harness;
#[path = "supervisor_deadline/slot_timers.rs"]
mod mb3;

crate::scenarios! { [meb1, mb5, vb4, za1] {
    transfer::losing_only_the_tick_triggers_a_deadline_reset,
    transfer::losing_both_timer_interrupts_leaves_the_hardware_gate,
} }

mod transfer {
    //! Disable timer interrupt generation while leaving other IRQs enabled.
    use crate::harness::unit::{MiioLink, Transfer, Unit};

    /// TIM3 supervises TIM4 on 4 Pro. Elsewhere TIM4 supervises TIM3
    /// on Elite or TIM2 on 4 and Smartmi. In each case CC1 requests
    /// the next pass and the update event is the independent deadline.
    fn lose_tick(keep_deadline: bool) {
        let mut u = Unit::running();
        let Transfer(sim) = &u.board else {
            unreachable!()
        };
        let fan = sim.timer();
        let deadline = if u.id == "vb4" {
            0x4000_0400
        } else {
            0x4000_0800
        };
        let sys = sim.b.mcu.sys.clone();
        let read = |at| sys.p.probe_read(&sys, at, 4);
        let dier = deadline + 0x0c;
        assert_eq!(read(dier) & 3, 3, "timer interrupts were not armed");
        assert_eq!(read(deadline) & 9, 9);
        assert_eq!(u.resets(), 0);
        let counter = deadline + 0x24;
        sys.watch_writes(Some((counter, counter + 4)));
        u.run(50);
        let writes = sys.take_watched_writes();
        let last = writes.last().expect("motor feed").0;
        let injected_us = u.transfer().mcu.ns() / 1000;
        let enabled = u32::from(keep_deadline);
        sys.p.probe_write(&sys, dier, 4, enabled);
        assert_eq!(read(dier) & 3, enabled);

        // Masking CC1 prevents future ticks. An already dispatched pass can
        // still feed CNT once. Observe it before the next 5 ms tick and
        // before a deadline reset can introduce a new boot's writes.
        u.run(1);
        let last = match sys.take_watched_writes().as_slice() {
            [] => last,
            [(cycle, _, 0)] => *cycle,
            writes => panic!("unexpected supervisor feeds after tick loss: {writes:?}"),
        };
        let feed_us = sys.p.f4.clocks.borrow().ns(last) / 1000;
        u.run(29);
        assert_eq!(u.clock(), 0, "fan still running after tick loss");
        let stop_us = u.transfer().fan.borrow().last_stop_us;
        assert!(
            stop_us <= injected_us + 20_100,
            "stop at {stop_us} us, tick masked at {injected_us} us"
        );
        assert!(
            (19_900..=20_100).contains(&stop_us.saturating_sub(feed_us)),
            "stop at {stop_us} us, last feed at {feed_us} us"
        );
        if keep_deadline {
            assert_eq!(u.resets(), 1, "deadline handler did not reset");
            assert_eq!(u.transfer().reset_log[0].1, "SYSRESETREQ");
        } else {
            assert_eq!(u.resets(), 0, "reset before the watchdog");
            assert_eq!(read(deadline) & 1, 0);
            assert_eq!(read(fan) & 1, 1, "software stopped the timer");
            u.run(3500);
            assert_eq!(u.resets(), 1, "watchdog did not end the hang");
            let watchdog = crate::harness::profile::watchdog(u.id);
            assert_eq!(u.transfer().reset_log[0].1, watchdog);
        }
    }

    pub fn losing_only_the_tick_triggers_a_deadline_reset() {
        lose_tick(true);
    }

    pub fn losing_both_timer_interrupts_leaves_the_hardware_gate() {
        lose_tick(false);
    }
}
