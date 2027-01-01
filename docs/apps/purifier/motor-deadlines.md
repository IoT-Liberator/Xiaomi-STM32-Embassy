# Motor supervision deadlines

On the three [segment profiles](motor-supervision.md#3c-and-4-lite), a completed
pass feeds SysTick and the independent watchdog. The 20 ms stop needs a
working interrupt path. With interrupts masked the watchdog resets the
controller after a nominal 200 ms at 40 kHz. The [interruption tests](../../../sim/cortexsim/tests/segmented/protection.rs)
exercise both paths. These profiles have no hardware gate on the fan clock.

## OLED timer gate

The [supervisor timer](../../../mcu/boards/purifier-boards/src/drivers/supervisor_timer.rs)
feeds a hardware gate on the fan clock. Each OLED board uses the same 10 µs tick,
compare value 499 (5 ms), reload value 1999 (20 ms) and one-pulse mode.
The gate closes when the deadline counter stops, including when every interrupt
is masked. An opening contact also stops the fan through its own interrupt.

| Board | Fan output | Trigger | Deadline source | Prescaler | Motor executor |
| --- | --- | --- | --- | ---: | --- |
| 3H | TIM5 CH2 | ITR2 | TIM4 | 559 | SPI4 |
| Elite | TIM3 CH2 | ITR3 | TIM4 | 719 | SPI4 |
| 4 | TIM2 CH2 | ITR3 | TIM4 | 719 | SPI3 |
| 4 Pro | TIM4 CH3 | ITR2 | TIM3 | 719 | SPI3 |
| Smartmi | TIM2 CH2 | ITR3 | TIM4 | 1199 | SPI3 |

The table uses the HAL timer names. In the
[GD32F30x manual, table 16-1, note 2](https://www.gd32mcu.com/data/documents/userManual/GD32F30x_User_Manual_Rev2.9.pdf)
the numbering starts with TIMER0. TIMER1 selects TIMER3_TRGO on ITI3.
TIMER3 selects TIMER2_TRGO on ITI2. The STM32F412 routes use RM0402.
The trigger paths and the physical stopping time remain unmeasured on hardware.

The [motor loop](../../../mcu/crates/purifier-core/src/motor.rs) arms the
deadline timer once before waiting for its first event. Each completed
motor step restarts the counter. The
[compare interrupt](../../../mcu/boards/purifier-boards/src/drivers/deadline.rs)
pends SDIO, which wakes the motor executor below the critical-section mask.
The executor runs ahead of the host and sensor UARTs. A busy display, storage
or sensor task can span several motor steps. A hang in thread mode allows the
motor executor to continue, but the watchdog resets the unit because it needs
progress from both executors. A hang in the motor executor itself trips the
deadline. The [common stop policy](fault-stop.md#after-a-stop-on-the-five-oled-profiles)
then applies. A debugger that has enabled halting debug changes this policy.

## Measuring control and motor scheduling

Run `cargo xtask sim --board mb3 --suite control_timing under_load -- --nocapture`
from `mcu/`. Repeat with each OLED selector. The [same workload](../../../sim/cortexsim/tests/control_timing.rs)
observes the longest interval between control passes and the
longest interval between hardware timer feeds separately. The former
includes time asleep waiting for the next event. A retained-RAM watchpoint
on 3H and peripheral write observers elsewhere read the CONTROL step (3).
Only the control task writes this value. The 3H particle task can also
write INPUT (1) while the control task sleeps.
Only the independent motor executor must keep feeding the timer within 20 ms.

## 3H register example

| Register | Setting at 56 MHz | Purpose |
|---|---|---|
| TIM4 PSC | 559 | 10 µs counter tick |
| TIM4 CCR1 | 499 | Compare interrupt at 5 ms |
| TIM4 ARR | 1999 | Update and one-pulse stop at 20 ms |
| TIM4 CR1 / CR2 | One-pulse / counter enable as TRGO | Export counting state |
| TIM4 DIER | Compare 1 and update enabled | Tick and deadline interrupts |
| TIM5 SMCR | Gated slave, ITR2 | Count only while TIM4 counts |

After arming, the supervisor feeds TIM4 at the end of each pass. The
TIM4 handler runs at priority 0, above the critical-section mask. On a
compare it pends the unused SDIO vector
(priority 5), whose handler wakes the supervisor. The motor interrupt executor uses the unused SPI4 vector
at priority 6.
The tick period is 5 ms plus step run time, counted from the feed. On update the priority 0
handler stops the channel.
The fault path attempts to log `fault: supervisor deadline missed` and follows
the [boot-attempt policy](../../firmware/boot-attempt.md). A late feed also detects
the latched miss. The watchdog does not survive into the stock bootloader.

At 10 µs per tick, 2000 ticks give 20 ms from the last feed. Each pass finishes
its log statements before feeding the timer. The claim is about the **fan clock**: without CPU or
interrupt assistance TIM5 stops producing clock transitions at most 20 ms after the last feed.
It is not a claim that the motor has stopped, nor that drive is removed in the electrical sense:
the gated output freezes at whichever level it had (see "Known limits"). The design constant is
below the 50 ms target used in the simulated door tests. Physical stopping time remains unmeasured.

A write to CNT does not reset the prescaler phase, so the compare falls
4.98–4.99 ms and the update 19.99–20.00 ms after the feed's CNT write. The trigger path from TIM4 to
TIM5 adds a few timer-clock cycles that are not measured here.

| Failure | Response |
|---|---|
| Lost tick interrupt | Gate closes. The deadline interrupt stops the output and enters fault handling. |
| Both timer interrupts lost | Gate closes. The watchdog is no longer fed and resets. |
| Supervisor stalled at priority 6 | Priority 0 deadline interrupt preempts, stops and enters fault handling. |
| A critical section that does not end (blocked logging) | Priority 0 deadline interrupt preempts, stops and enters fault handling. |
| Interrupts masked with PRIMASK (start-up, fault handlers) | Gate closes. The interrupt stop cannot run. The watchdog resets. |
| CPU lock-up | Gate closes without CPU assistance. The watchdog resets. |
| Stray write stops TIM4 | Gate closes immediately. |

## Interrupt priorities

`critical_section::with` raises BASEPRI to priority 1 instead of setting PRIMASK
(`purifier_boards::critical`). Initialization keeps interrupts masked until every driver exists, then puts all
interrupt lines (97 on STM32F412, 60 in the GD32 vector table) at priority 2 (the HAL leaves the lines it enables at priority 0), gives the tick
forwarder, the motor executor and the UARTs their levels, and raises the deadline timer alone to priority 0.
Before enabling interrupts, [startup](../../../mcu/boards/purifier-boards/src/drivers/critical.rs)
sets AIRCR.PRIGROUP to zero so all priority bits select preemption levels. It clears
BASEPRI, then enables interrupts and faults together. A critical section excludes
every handler that may use one, while the deadline handler can still preempt it.
The [3H hand-off test](../../../sim/cortexsim/tests/handoff.rs) starts with PRIGROUP
set to seven and BASEPRI raised. CortexSim checks the AIRCR value and the
effect of BASEPRI. It does not model subpriority arbitration or FAULTMASK.

Code at priority 0 must not touch anything a critical section protects.
The deadline handler (TIM3 on 4 Pro, TIM4 elsewhere) reads and clears
timer flags, pends an interrupt, and on a miss writes
timer and GPIO registers and never returns. Its log line is skipped when the interrupted code held
a critical section (BASEPRI was raised), because the logger holds one for a whole statement and
may be in the middle of a frame.

PRIMASK can still mask the handler during startup, fault handling and
[update entry](../../firmware/update-entry.md). The gate also works when the CPU stalls,
subject to the frozen-level limitation below.

## Simulation evidence

The [interrupt loss tests](../../../sim/cortexsim/tests/supervisor_deadline.rs)
disable the compare interrupt with the fan running. If the update
interrupt remains enabled, the deadline handler requests a system
reset. If both interrupts are lost, the gate stops the clock with the
fan timer still enabled. The watchdog resets the controller later.

[The scenarios for Elite, 4, 4 Pro and Smartmi](../../../sim/cortexsim/tests/main_loop_timing.rs)
check the trigger and timing registers, then hang thread mode with PRIMASK set.
The fan timer and its output channel must stay enabled while the clock transitions
cease within 20.1 ms of the last feed. Further cases stall the motor executor,
hang thread mode inside a BASEPRI critical section, and hang it with interrupts
enabled. The load test measures the gaps between consecutive feeds during host
traffic, door changes and absent sensors.

On 3H, CortexSim models the TIM4 trigger output and the TIM5 gate input from their registers.
The fan follows the resulting output wave. The tests also watch the firmware's writes to
TIM4 and TIM5, so that they can count feeds and tell a gate stop from an interrupt stop.

The [3H tests](../../../sim/cortexsim/tests/supervisor_deadline/slot_timers.rs) inject failures from outside the packed application.

- `fan_timer_is_gated_by_the_deadline_timer` checks configuration.
- `lost_supervisor_tick_stops_the_clock_and_requests_a_reset` checks the interrupt stop.
- `lost_timer_interrupts_close_the_hardware_gate` checks gate-only operation.
- `stalled_supervisor_is_preempted_by_the_deadline_interrupt` checks preemption.
- `supervisor_starved_by_a_critical_section_is_stopped_by_the_deadline_interrupt` enters a
  critical section in thread mode and never leaves it: the handler must stop the timer itself.
- `only_the_supervisor_deadline_is_above_the_critical_section_mask` reads all 97 priority bytes.
- `masked_interrupts_close_the_hardware_gate` sets PRIMASK and spins, with timer registers
  untouched: only the gate acts.

Each fault test steps 1 ms at a time until TIM4 in its one-pulse mode
has cleared CR1.CEN: until then the fan clock must still run, and within 1 ms after it
the model must report a stop at a time that agrees with the observation. On top of that the tests
assert a stop within 20.1 ms of the last feed (a check of the configured deadline: the model
computes the stop from the firmware's register writes), exactly one count write to a stopped
timer (the arming feed), and 50 ms from the loss where a loss is injected. The model applies the
prescaler at an update event only (UG or expiry), as the hardware does, and does not let a count
write restart an expired timer. What the simulation cannot show: the level PA1 freezes at, the
driver's reaction to it, trigger propagation, and interrupt latency under real contention. A lost
interrupt is injected by clearing TIM4 DIER bits, which models disabled interrupt generation, not a
lost NVIC delivery. Named tests notice the [defects](../../../sim/cortexsim/defects/) `deadline-ungated`,
`deadline-fed-by-tick`, `deadline-irq-ignored` and `deadline-maskable`
(TIM4 at the masked level).

## Known limits

- On all five boards, gating freezes the output at its current level. The
  driver's response with the pin held high or low is unverified. When the
  deadline interrupt runs, the software clears the output enable and stops
  the counter. This disables the waveform. The electrical level also depends
  on the board. A candidate for driving a defined inactive level from software
  is the timer's forced inactive compare mode, with the board polarity taken
  into account. It would also require the CPU to run.
- A write to CNT preserves the prescaler phase. The compare occurs at
  4.98–4.99 ms and overflow at 19.99–20.00 ms after a feed. Trigger propagation
  and interrupt latency under real contention remain unmeasured.
- A long critical section or sustained higher-priority load can trip the deadline.
  The 3H RTT log never waits for a reader.
- The debugger freeze covers the deadline timer, the time driver (TIM2 on
  3H and TIM5 elsewhere) and the watchdog. A probe can clear these bits.
  See [debug halts](fault-stop.md#debug-halts-on-3h).
