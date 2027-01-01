//! Interlocks, contact stops, stall recovery and air treatment power.
mod harness;

#[path = "safety/doors_and_charging.rs"]
mod doors_and_charging;
#[path = "safety/fan_interlock.rs"]
mod fan_interlock;

crate::scenarios! { [mb3] {
    fan_interlock::fan_starts_with_door_closed,
    fan_interlock::an_open_door_stops_the_fan_clock_within_50_ms,
    fan_interlock::the_fan_never_starts_with_the_door_open_at_boot,
    fan_interlock::a_closed_door_restarts_the_fan_only_after_the_debounce_and_rate_limit,
    fan_interlock::a_sustained_opening_switches_off_a_running_unit_until_a_new_command,
    fan_interlock::a_confirmed_open_door_refuses_power_even_if_already_off,
    fan_interlock::a_lasting_stall_stops_the_motor_which_retries_twice_and_then_latches,
    fan_interlock::latch_survives_the_fault_going_away,
    fan_interlock::the_motor_recovers_from_a_transient_stall,
    fan_interlock::healthy_fan_runs_for_30_s_without_a_stop,
    fan_interlock::an_open_door_is_caught_by_the_poll_without_an_edge_interrupt,
    fan_interlock::the_fan_stays_stopped_when_the_door_opens_during_backoff_or_latch,
    fan_interlock::the_motor_stops_and_retries_after_a_stall_in_healthy_running,
    fan_interlock::noise_pulses_while_stopped_do_not_start_or_unlatch_the_motor,
    fan_interlock::the_line_of_an_unknown_brake_is_never_driven,
} }

crate::scenarios! { [meb1, mb5, vb4] {
    doors_and_charging::stops_charging_at_an_open_door,
} }

mod lid {
    crate::scenarios! { [mb5, vb4] {
        doors_and_charging::stays_off_after_an_open_door,
    } }
}

mod plasma {
    crate::scenarios! { [meb1] {
        doors_and_charging::keeps_its_plasma_out_of_sleep,
    } }
}

use harness::unit::{MiioLink, Unit};

#[test]
fn the_motor_preempts_a_hung_main_task_until_the_watchdog_resets_the_unit() {
    let mut u = Unit::running();
    u.hang();
    u.run(200);
    assert!(
        u.clock() > 0 && u.resets() == 0,
        "{}: motor did not preempt the hang",
        u.id
    );
    u.run(3500);
    assert_eq!(u.resets(), 1, "{}: watchdog failed to reset", u.id);
}

#[test]
fn the_motor_executor_is_preempted_if_it_stalls() {
    let mut u = Unit::running();
    let at = u.endless_loop();
    let level = 16 + u.expected().motor_irq;
    u.go_to_from(level, at);
    assert_eq!(u.board.b.mcu.cpu.ipsr & 0x1ff, level);
    u.run(30);
    assert_eq!(u.resets(), 1, "deadline did not preempt the motor task");
    assert_eq!(u.clock(), 0);
}

#[path = "safety/contact_and_stall.rs"]
mod contact_and_stall;

// Receiver assemblies use the contact and status fixtures below. Both paths
// cancel power on a sustained opening. Brief edges are covered separately.
mod transfer {
    crate::scenarios! { [meb1, mb5, vb4, za1] {
        contact_and_stall::saved_power_cannot_start_the_fan_behind_an_open_contact,
        contact_and_stall::polling_stops_the_fan_even_without_the_contact_irq,
        contact_and_stall::a_transient_stall_recovers_after_the_backoff,
        contact_and_stall::a_persistent_stall_retries_twice_and_ignores_noise_when_latched,
        contact_and_stall::a_contact_opened_in_backoff_cancels_the_retry,
        contact_and_stall::a_healthy_motor_reports_the_measured_speed_for_thirty_seconds,
        contact_and_stall::a_stall_in_backoff_cannot_be_cancelled_by_a_new_speed,
    } }
}
