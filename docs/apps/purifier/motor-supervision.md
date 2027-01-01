# Motor supervision

All eight boards run [`MotorLoop::drive`](../../../mcu/crates/purifier-core/src/motor.rs).
The [supervisor](../../../mcu/crates/purifier-core/src/supervisor.rs) accepts a request
in RPM, a monotonic time, the door state and tachometer pulses since the last
step. One pulse stream also feeds the one-second RPM meter. The loop applies
an eligible local acknowledgement, decides drive and reports the result. Door
and stall stops take precedence over a requested speed. A host or panel
command cannot write the motor timer directly.

The supervisor keeps nominal RPM at one-RPM resolution. An accepted edit
that produces the same timer output updates the nominal value immediately.
It leaves the timer running and preserves the 500 ms interval from the
last physical change. Stops bypass that interval and restart it. The
[timer comparison](../../../mcu/crates/purifier-core/src/fan.rs) uses the final
registers on OLED drives. The supervisor takes its `TimerResolution`
implementation at compile time. On 4 Pro and Smartmi, for example, requests of
1484 and 1488 RPM map to 371 and 372 Hz, yet both yield a period of 336
ticks. The [driver tests](../../../mcu/products/purifier/tests/motor.rs) sweep
every nominal RPM in each registered drive range.

## 3C and 4 Lite

The [polling adapter](../../../mcu/apps/purifier/src/motor/polled.rs) samples
rising tachometer edges on every pass. The
[board profile](../../../mcu/boards/purifier-boards/src/board/profile.rs) supplies
the pulse count and [motor limits](../../../mcu/products/purifier/motor.rs).
Both 3C profiles allow 300–2,200 RPM (75–550 Hz) for direct Favorite requests.
The 4 Lite uses 420–1,896 RPM (105–474 Hz). At 1 MHz each whole Hz
in these ranges gives a distinct rounded period. The polled adapter
can therefore compare whole-Hz commands and leave the register calculation
to the [timer writer](../../../mcu/apps/purifier/src/runtime/cooperative/registers.rs).
The zero-sized `WholeHzClock` uses that equivalence directly, keeping the
OLED divider code out of the STM32F030 build.
The [Favorite tests](../../../mcu/apps/purifier/tests/segmented/controls.rs)
check 1200 → 1203 → 1204 RPM and the next 500 ms boundary.
Monitoring starts with drive. At 6,001 ms
without feedback the first stall latches with no automatic retry.

The [deadline](../../../mcu/apps/purifier/src/runtime/cooperative/boot.rs) uses
SysTick at 20 ms. With interrupts masked only the independent watchdog
can reset a stalled CPU. A watchdog reset, a retained stall or an invalid
warm-start record blocks remote restart until a fresh local Power tap.
A cold start ignores retained RAM and starts with power off.
[Reset scenarios](../../../sim/cortexsim/tests/segmented/protection.rs) emulate retained
SRAM and reset flags. Whether the original loader preserves them is unknown.

## OLED controllers

[The interrupt adapter](../../../mcu/apps/purifier/src/motor/interrupt.rs) calls the shared
decision through `MotorLoop::pass`. Only a completed pass feeds the deadline
timer, which requests the next pass about 5 ms later. The
[control task](../../../mcu/apps/purifier/src/runtime/control.rs) publishes speed
and auxiliary outputs together through [one atomic request](../../../mcu/crates/purifier-runtime/src/motor.rs).
All eight targets use `RpmSupervisor` with
[`SpeedLimits<Rpm>`](../../../mcu/crates/purifier-core/src/motor_params.rs).
Requests, stall thresholds and decisions use the
same unit. Each minimum below is also the stall threshold.
The [timer profiles](../../../mcu/products/purifier/motor.rs)
determine the waveform at the board boundary.

| Model | Supervisor range in RPM | Fan clock | Additional condition |
| --- | ---: | --- | --- |
| 3H | 388–2,200 | TIM5 CH2, 97–550 Hz | Whole Hz, four RPM per Hz |
| Elite | 470–1,700 | TIM3 CH2, active low | Supply must be ready before the clock starts |
| 4 | 450–2,000 | TIM2 CH2 | 500 ms at minimum on start |
| 4 Pro | 490–1,650 | TIM4 CH3 | 500 ms at minimum on start |
| Smartmi | 420–2,150 | TIM2 CH2 | — |

On Elite, 4, 4 Pro and Smartmi the limits come
from the [Sleep and highest Auto speeds](../../../mcu/products/purifier/motor.rs) of the selected product.
All five use a 500 ms minimum interval between running timer changes, 5 s
of spin-up grace, a 2 s stall window, 10 s of backoff and two retries.
A healthy run resets the retry counter after 30 s.

The [boot qualification](../../firmware/boot-attempt.md) also uses progressing motor
supervision, including while the fan is stopped. Neither radio traffic nor
tachometer pulses are required to qualify a stopped start. The
[`local_auto_without_radio_replies` scenario](../../../sim/cortexsim/tests/startup.rs)
checks qualification, local startup and contact stop on each OLED profile
while the radio stays silent.

```mermaid
stateDiagram-v2
    Healthy --> Backoff: stall, retries remain
    Healthy --> Latched: stall, retries exhausted
    Backoff --> Healthy: backoff expires
    Latched --> Healthy: clear fault
```

## Rules and boundaries

| Rules | Behavior |
| --- | --- |
| R1–R2 | Missing parameters or a door that is open or unknown inhibit running. |
| R3–R5 | Stop takes effect immediately and counts as a change. The latest running request wins after the minimum interval. Requests survive door and backoff inhibits. |
| R6–R7 | Applied drive at or above the threshold starts the grace period. A pulse must arrive strictly before the stall deadline. A stall enters backoff or latches the fault. Stops and speed changes cannot erase retry history. Continuous healthy operation resets the counter. |
| R8–R11 | Invalid limits are rejected. Time arithmetic saturates. Equal timestamps add zero elapsed time. Below the threshold there is no stall detection. |
| R12 | Cumulative monitored time without an accepted pulse survives stops. Cycling power demand or the door cannot restart the grace period indefinitely. Pulses reported while stopped do not count as recovery. |
| R13–R14 | A sampling gap at least as long as the stall window after monitored running counts as a stall, even with pulses. Backward time after any running output also records a stall. Neither case shortens backoff. |

For R6–R7, the [output adapter](../../../mcu/apps/purifier/src/motor/outputs.rs)
can still return `Stop` after the supervisor decides to run. This ends
the current monitoring period and preserves both the retry history and
the accumulated running time without a pulse. A gap in supervision
still counts from the decision to run.

On Elite the [300 ms supply lead](../../../mcu/products/purifier/motor/supply.rs)
precedes the fan clock. With uninterrupted drive, regular passes and
no feedback, the first stall is due 7 s after drive begins on every OLED board.
The [Elite scenario](../../../sim/cortexsim/tests/particles/particle_sensor.rs)
`rotor_receives_the_full_grace_after_supply_preparation` measures this
interval from the first timer output.

The supervisor accepts only ordered nonzero limits, a nonzero stall
window, a change interval of at least 500 ms, a backoff at least as
long as that interval, a healthy reset at least as long as the window
and at most ten retries. Zero retries latches on the first stall.

## Tests by rule

The [supervisor tests](../../../mcu/crates/purifier-core/tests/supervisor.rs) check
the boundaries below. The [property tests](../../../mcu/crates/purifier-core/tests/supervisor_prop.rs)
cover combinations of time intervals, contact states, tachometer pulses,
speed requests and fault acknowledgements.

| Rules | Unit tests |
| --- | --- |
| R1–R2 | `without_parameters_the_motor_never_runs`<br>`a_door_that_is_not_known_closed_stops_the_motor_at_once` |
| R3–R5 | `a_stop_is_immediate_and_starts_the_interval_before_the_next_run`<br>`the_latest_request_is_clamped_and_waits_for_the_interval`<br>`the_retry_delay_runs_on_while_the_door_is_open` |
| R6–R7 | `a_stall_is_found_at_the_exact_limit_and_retried_a_limited_number_of_times`<br>`a_pulse_at_the_stall_limit_comes_too_late`<br>`a_pulse_one_millisecond_before_the_limit_is_accepted`<br>`a_speed_change_does_not_restart_the_grace_and_without_retries_a_stall_latches`<br>`stalls_are_counted_across_stops_until_a_healthy_run`<br>`clearing_does_nothing_unless_the_fault_is_latched` |
| R8–R11 | `time_saturates_and_a_jump_back_stops_a_running_motor`<br>`below_the_threshold_no_stall_is_detected`<br>`parameters_that_break_a_rule_are_refused` |
| R12 | `switching_off_and_on_cannot_hide_a_locked_rotor`<br>`opening_the_door_cannot_hide_a_locked_rotor`<br>`a_pulse_while_running_clears_the_time_without_pulses`<br>`pulses_while_stopped_are_no_sign_of_recovery` |
| R13–R14 | `a_late_look_is_a_stall_even_with_a_pulse`<br>`a_gap_just_below_the_window_with_a_pulse_is_healthy`<br>`a_gap_of_exactly_the_window_is_a_stall`<br>`a_gap_does_not_count_as_a_healthy_run`<br>`a_stall_with_two_reasons_counts_once`<br>`a_step_back_in_time_while_running_is_a_stall`<br>`time_goes_back_until_it_passes_the_latest_time_seen`<br>`a_step_back_in_time_does_not_shorten_the_retry_delay`<br>`a_step_back_in_time_while_stopped_does_not_shorten_the_interval` |

## Fault clearing and timing

On OLED boards a latched stall survives a processor reset. The
[motor task](../../../mcu/apps/purifier/src/motor/interrupt.rs) records the latch on change
before applying drive. All eight profiles restore it in `MotorLoop::start`
before the first motor sample. A user can confirm a
[fan restart](controls.md) at the panel. On Elite, 4, 4 Pro and Smartmi,
switching back on with the local power key also requests a clear.
Host power commands preserve the latch. On all OLED profiles the
[request mailbox](../../../mcu/crates/purifier-runtime/src/motor.rs) requires an
existing latch and closed contacts twice, when the panel acknowledges the
fault and when the motor interrupt consumes that acknowledgement. An
opening at the second check discards the request. The supervisor still
requires qualified closure before the timer can start.

A positive pulse count is evidence of edges, not adequate fan speed.
The algorithm also needs continuing control passes and a working time
source. [Door and motor drivers](../../drivers/motors/contacts-and-feedback.md) describe the
different IRQ paths. [Deadline supervision](motor-deadlines.md)
covers the timer gate and interrupt priorities on all five boards.
[Service 91](../../protocols/service-91/README.md#applicability) reports faults.
