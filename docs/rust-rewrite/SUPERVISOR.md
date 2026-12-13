# Motor safety supervisor

The core accepts requested clock frequency in Hz and tach pulse counts. `Stop`
is an abstract board-defined safe stop. Time is injected in milliseconds.

```mermaid
stateDiagram-v2
    Healthy --> Backoff: stall, retries remain
    Healthy --> Latched: stall, retries exhausted
    Backoff --> Healthy: backoff expires
    Latched --> Healthy: clear fault
```

| Parameter | Validation and meaning |
|---|---|
| min_run_hz | Nonzero minimum running frequency. |
| max_hz | Maximum frequency, at least the threshold. |
| stall_threshold_hz | Frequency between minimum and maximum inclusive. |
| spinup_grace_ms | Per-episode spin-up grace in milliseconds. |
| stall_window_ms | Nonzero no-pulse timeout in milliseconds. |
| retry_backoff_ms | Milliseconds, at least the minimum change interval. |
| max_retries | At most 10; zero latches at the first stall. |
| healthy_reset_ms | Milliseconds, at least the stall window. |
| min_change_interval_ms | At least 500 milliseconds. |

| ID | Rule | Invariant | Tests |
|---|---|---|---|
| R1 | Unknown parameters always stop and set PARAMS_UNKNOWN; an unknown or open door also sets DOOR. | S7, S1 | r1_unknown_params_fail_closed, p2_unknown_params_never_run |
| R2 | A door that is not known closed immediately stops the motor and sets DOOR. | S1 | r2_door_edge_stops_immediately, p1_p3_p4_p5_p7_sequences |
| R3 | Stop requests and inhibits take effect immediately; a transition to Stop counts as a change. | S1, S5 | r3_stop_immediate_and_counts_as_change |
| R4 | Clamp nonzero requests to the configured frequency range. Changes to a different Run wait for the minimum interval since the last change; the latest request wins. | S5 | r4_clamp_latest_and_limit, p1_p3_p4_p5_p7_sequences |
| R5 | Stored requests restart after door and backoff inhibits end, subject to R4. | S1, S2, S5 | r5_backoff_and_door_timers_are_independent |
| R6 | Continuous monitored running arms after grace; no pulses for the window records a stall. Deadlines use step timestamps: a pulse is credited to its reporting step and must arrive strictly before the deadline. Stop and enter backoff or latch if retries are exhausted; only a deliberate local clear releases the latch. | S2 | r6_boundary_pulse_and_bounded_retries, r6_pulse_at_deadline_does_not_hide_expiry, r6_pulse_one_ms_before_deadline_is_accepted, r6_frequency_change_does_not_restart_grace_and_zero_retries_latch, p6_dead_tach_has_bounded_run_episodes |
| R7 | Attempts persist across stops; only clearing a latch or continuous armed healthy operation resets them. Clear is a no-op in Healthy and Backoff and does not override other inhibits. | S2 | r7_attempts_persist_through_stops_and_reset_after_healthy_run, r7_clear_fault_is_a_no_op_unless_latched, p9_polled_clears_preserve_pulseless_bound |
| R8 | Backwards timestamps never credit elapsed time and stop a running motor; repeated timestamps credit zero. Arithmetic saturates without panics. | S1, S2, S5 | r8_time_saturates_and_same_time_is_safe, r14_backwards_time_stops_and_counts_a_stall |
| R9 | Running below the configured stall threshold has no stall detection. | S2 | r9_below_threshold_does_not_stall |
| R10 | Only validated parameters are accepted: frequency ordering, nonzero window, minimum change interval, backoff and healthy durations, and retry limit follow the table. | S2, S5, S7 | r10_rejects_each_invalid_parameter_rule |
| R11 | Library code has no panicking paths, unchecked arithmetic, indexing, or truncating casts. | S1, S2, S5, S7 | p1_p3_p4_p5_p7_sequences, host Clippy |
| R12 | Add elapsed time while the previous output was monitored Run and no pulses were reported; a pulse in that state resets the budget. At grace plus window, record a stall; only a monitored pulse, stall, or a successful latch clear resets the budget. | S2 | r12_request_toggle_cannot_hide_a_locked_rotor, r12_door_cycling_cannot_hide_a_locked_rotor, r12_pulse_resets_budget, r12_pulses_while_stopped_are_ignored, p8_pulseless_run_is_bounded |
| R13 | A gap at least as long as the stall window after monitored Run records one stall even if pulses are reported; those pulses are ignored. R13 precedes R12 and R6. | S2 | r13_late_pulse_after_gap_is_a_stall, r13_gap_exactly_window_is_stall, r13_gap_just_below_window_with_pulse_is_healthy, r13_gap_cannot_satisfy_healthy_reset, r13_overlapping_stall_conditions_count_once |
| R14 | Backwards time after any Run records a stall and stops the motor. All stored timestamps use a clock clamped to the latest time seen, so a backwards glitch cannot shorten a backoff or bypass the rate limit. | S2, S5 | r14_backwards_time_stops_and_counts_a_stall, r14_previous_step_does_not_move_backwards, r14_backwards_glitch_cannot_shorten_backoff_or_rate_limit, r14_backwards_time_while_stopped_cannot_bypass_rate_limit |

## Caller obligations

- Call `step` on every door edge and at a period well below the stall window and the S1 reaction bound.
- Use the monotonic system clock. A stuck clock is outside this core’s detection; see [SUPERVISOR_DEADLINE.md](SUPERVISOR_DEADLINE.md).
- Apply `Output.drive` verbatim and pass tach pulse counts since the previous step.
- Construct a new `Supervisor` on each boot.
- Wire `clear_fault` only to a deliberate local panel action, never a link command or automatic path. After a successful clear, at most `max_retries + 1` consecutive stall events (consecutive = no healthy reset under R7 between them) are recorded before the next latch. Between recorded stalls, cumulative monitored run time without an intervening accepted pulse is bounded by `spinup_grace_ms + stall_window_ms` plus one step period (R12), given the clock and sampling obligations.
- Supply parameters only from bench-verified board data; never guess them.

## Open items

- Stall threshold, timings, and tach characteristics need WP-0.4 bench data.
- Stall detection is a no-pulse detector: any positive count is taken as rotation. It does not prove adequate speed or reject noise. Pulse qualification and minimum pulse rate need bench data and must be resolved before hardware use.
- No stall detection is performed below the threshold (R9).
- Board meaning of Stop, including the unproven brake line, remains unresolved.
- The independent deadline gates the fan clock on lost supervisor progress; see [SUPERVISOR_DEADLINE.md](SUPERVISOR_DEADLINE.md).
- The app maps `Inhibit` and `StallState` to bits 0 (stall) and 1 (latched) of the service 91 fault mask 91:3.
