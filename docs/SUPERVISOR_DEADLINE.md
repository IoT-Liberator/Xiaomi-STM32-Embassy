# Motor supervision deadlines

| Board | Loss of control-loop progress |
| --- | --- |
| 3H | TIM4 gates TIM5 after 20 ms. The timer gate does not require the CPU to service an interrupt. |
| 4 Pro | [TIM3](../mcu/boards/purifier-ports/src/board/deadline.rs) arms on the first drive call. Its 150 ms deadline interrupt disables TIM4 PWM and latches the failure. Masking the interrupt can delay the stop. |
| Elite, 4, Smartmi | Contact interrupts and the application loop can stop the fan. No independent progress deadline is implemented. |

The rest of this page describes the [3H board](PINMAP_AC-M6-B01.md).
The [fault policy](FAULT_STOP.md) determines reset or halt after a miss.
Bench debugging changes that policy while halting debug is enabled.

## 3H timer design

| Register | Setting at 56 MHz | Purpose |
|---|---|---|
| TIM4 PSC | 559 | 10 µs counter tick |
| TIM4 CCR1 | 499 | Compare interrupt at 5 ms |
| TIM4 ARR | 1999 | Update and one-pulse stop at 20 ms |
| TIM4 CR1 / CR2 | One-pulse / counter enable as TRGO | Export counting state |
| TIM4 DIER | Compare 1 and update enabled | Tick and deadline interrupts |
| TIM5 SMCR | Gated slave, ITR2 | Count only while TIM4 counts |

The supervisor feeds TIM4 as the last statement of each loop iteration. The TIM4 handler runs at
priority 0, above the critical-section mask (next section); on a compare it pends the unused SDIO vector
(priority 5), whose handler wakes the supervisor. The motor interrupt executor uses the unused SPI4 vector
at priority 6.
The tick period is 5 ms plus step run time, counted from the feed. On update the priority 0
handler stops the channel and asserts the brake in the fan-brake build.
The fault path attempts to log `fault: supervisor deadline missed` and follows
the [boot-attempt policy](BOOT_ATTEMPT.md). A late feed also detects
the latched miss. No watchdog survives into the stock bootloader.

At 10 µs per tick, 2000 ticks give 20 ms from the last feed, and the feed follows a completed
step (including its log statements). The claim is about the **fan clock**: without CPU or
interrupt assistance TIM5 stops producing clock transitions at most 20 ms after the last feed.
It is not a claim that the motor has stopped, nor that drive is removed in the electrical sense:
the gated output freezes at whichever level it had (see "Known limits"). The design constant is
below the 50 ms target used in the simulated door tests. Physical stopping time remains unmeasured.

Timing tolerances: a write to CNT does not reset the prescaler phase, so the compare falls
4.98–4.99 ms and the update 19.99–20.00 ms after the feed's CNT write; the trigger path from TIM4 to
TIM5 adds a few timer-clock cycles that are not measured here.

| Failure | Response |
|---|---|
| Lost tick interrupt | Gate closes; deadline interrupt stops and enters fault handling. |
| Both timer interrupts lost | Gate closes; firmware continues without reporting the miss yet. |
| Supervisor stalled at priority 6 | Priority 0 deadline interrupt preempts, stops and enters fault handling. |
| A critical section that does not end (blocked logging) | Priority 0 deadline interrupt preempts, stops, asserts the optional brake and enters fault handling. |
| Interrupts masked with PRIMASK (start-up, fault handlers) | Gate closes; interrupt stop and brake cannot run. |
| CPU lock-up | Gate closes without CPU assistance. |
| Stray write stops TIM4 | Gate closes immediately. |

## Interrupt priorities

`critical_section::with` raises BASEPRI to priority 1 instead of setting PRIMASK
(`board_3h::critical`). `main` keeps interrupts masked until every driver exists, then puts all 97
interrupt lines at priority 2 (the HAL leaves the lines it enables at priority 0), gives the tick
forwarder, the motor executor and the UARTs their levels, and raises TIM4 alone to priority 0.
A critical section therefore excludes every handler that may use one, as before, but not the
deadline handler.

The rule that makes this sound: code at priority 0 must not touch anything a critical section
protects. The TIM4 handler reads and clears timer flags, pends an interrupt, and on a miss writes
timer and GPIO registers and never returns. Its log line is skipped when the interrupted code held
a critical section (BASEPRI was raised), because the logger holds one for a whole statement and
may be in the middle of a frame.

PRIMASK can still mask the handler during startup, fault handling and
[update entry](UPDATE_ENTRY.md). The gate also works when the CPU stalls,
subject to the frozen-level limitation below.

## Simulation evidence

Renode 1.16.1 does not model timer slave modes. The fan model applies the gate from
TIM5 SMCR and TIM4 CR1, CR2, CNT, PSC and ARR writes, including 16- and 32-bit writes.
Every 1 ms it cross-checks its counting shadow against Renode's one-pulse timer via
`ShadowMismatches`. It exposes `Gated`, `GateOpen`, `GateStops`, `Feeds`,
`LastFeedVirtualUs` and `TimerEnabled`. Renode re-arms compare only when CCR1 is
written after CNT, so each feed rewrites CCR1; this is harmless on hardware.

The `fault.robot` deadline tests run in clock-only and fan-brake fault builds:

- `Fan Timer Is Gated By The Deadline Timer` checks configuration.
- `S3b Lost Supervisor Tick Stops The Clock And Halts` checks the interrupt stop.
- `S3b Lost Timer Interrupts Close The Hardware Gate` checks gate-only operation.
- `S3b Stalled Supervisor Is Preempted By The Deadline Interrupt` checks preemption.
- `S3b Supervisor Starved By A Critical Section Is Stopped By The Deadline Interrupt` enters a
  critical section in thread mode and never leaves it: the handler must stop the timer itself
  and, in the fan-brake build, assert the brake.
- `Only The Supervisor Deadline Is Above The Critical-Section Mask` reads all 97 priority bytes.
- `S3b Masked Interrupts Close The Hardware Gate` sets PRIMASK and spins, with timer registers
  untouched: only the gate acts.

Each fault test steps 1 ms at a time until Renode's own TIM4 (its one-pulse implementation, not the
fan model) has cleared CR1.CEN: until then the fan clock must still run, and within 1 ms after it
the model must report a stop at a time that agrees with the observation. On top of that the tests
assert a stop within 20.1 ms of the last feed (a check of the configured deadline: the model
computes the stop from the firmware's register writes), exactly one count write to a stopped
timer (the arming feed), and 50 ms from the loss where a loss is injected. The model applies the
prescaler at an update event only (UG or expiry), as the hardware does, and does not let a count
write restart an expired timer. What the simulation cannot show: the level PA1 freezes at, the
driver's reaction to it, trigger propagation, and interrupt latency under real contention. A lost
interrupt is injected by clearing TIM4 DIER bits, which models disabled interrupt generation, not a
lost NVIC delivery. Named tests reject `mutant-deadline-ungated`,
`mutant-deadline-fed-by-tick`, `mutant-deadline-irq-ignored` and `mutant-deadline-maskable`
(TIM4 at the masked level).

## Known limits

- Gating TIM5 freezes PA1 at its current level, high or low. The fan driver's response to each
  level is unproven: hardware-in-the-loop evidence for both frozen levels is required before the
  gate may be counted as removing drive, and the stop strategy must change if either level is
  unsafe (same status as both stop variants).
- The supervisor logs before it feeds. A log transport that blocks for 20 ms, a long critical
  section or sustained higher-priority interrupt load trips the deadline and enters fault handling.
  No worst-case bound is established for RTT or the simulation logger. The hardware release build
  needs a non-blocking log transport.
- In the fan-brake build only the interrupt path asserts the brake. It runs inside any critical
  section, but not with PRIMASK set and not on a processor that executes nothing; for those two
  cases the brake stays released and PA1 freezes at its current level. A design that ends the
  clock at a defined level without the processor (a third timer generating one pulse per period,
  gated by the deadline) is possible on this part and is a candidate if the bench shows that a
  frozen high level is not safe.
- ITR2 = TIM4 comes from the reference manual and is unverified on the board.
- See [debug halts](FAULT_STOP.md#debug-halts-on-3h) for the TIM2/TIM4 freeze and debugger-specific recovery path.
- A stray write stopping TIM4 closes the gate at once; this is not simulated because
  monitor writes bypass the model hooks.
- If both TIM4 interrupts are lost, the firmware continues with the fan gated off and
  does not report it yet.
- The 20 ms deadline is a design constant, not a measurement.
