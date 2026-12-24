# Fault handling by board

The [common supervisor](SUPERVISOR.md) handles expected conditions such as
an open door and a stalled fan. This page covers processor faults and
interrupt failures.

## Emulator-only targets

Elite, 4, 4 Pro and Smartmi share an [exception path](../mcu/apps/app-purifier/src/main.rs).
On panic, HardFault or an unexpected interrupt, it masks interrupts,
disables the selected fan channel and timer. Elite, 4 and Smartmi then wait
in a loop. They have no boot-attempt record. No board here has the 3H's
brake feature or TIM4 gate.

### 4 Pro

[Its start code](../mcu/boards/purifier-ports/src/board/start.rs) follows the
[3H policy](BOOT_ATTEMPT.md) with the same record, in backup data registers 9 and
10. They survive a reset whatever the loader does with RAM. The original firmware
uses registers 1 and 2. A power cycle starts a new count.

- A fault stops the fan and the buzzer and resets. The healthy mark comes after
  six slices of 500 ms in which the main loop ran. Before it the start counts as
  failed.
- A 3 s watchdog runs from the first instructions on and turns a hang into a
  reset. The [latched TIM3 timeout](SUPERVISOR_DEADLINE.md) stops the fan after
  150 ms, ahead of the watchdog.
- A panic, a fault or a hang behind the mark starts the application again, in the
  saved mode. The third one keeps it stopped until a power cycle. Ten minutes of
  good running clear that count.
- A latched motor fault has nothing to do with this. It lasts until the unit is
  switched off and on or loses power.
- After three failed starts in a row the fourth runs nothing. With the
  [`stock-loader` feature](UPDATE_ENTRY.md#4-pro) it hands over to the loader.
- Before RAM is initialised it masks interrupts, selects its own stack and
  puts the clock, SysTick, DMA and peripherals back to reset. What the loader
  leaves behind is not known.

## 3H runtime

A panic, HardFault, NMI, or unhandled interrupt stops TIM5 channel 2 as the
first action of its handler, before diagnostics. The fault stop also silences the buzzer after the fan stop. A second fault before both
TIM5 writes complete can lock the core; the independent deadline still gates the fan clock. The handlers mask
interrupts and write the stop once before diagnostics. Repeated stop writes
start after diagnostics return; a blocking logger can prevent them, although
the clock is already stopped and interrupts are masked. Before the healthy mark the handler requests a system reset; afterwards it halts until power cycle
(see [boot attempts](BOOT_ATTEMPT.md)).
The fan-brake build asserts PC2 before reset; reset releases it as the ports return to reset state
(PC2 floats, a bench item). The clock-only build leaves it untouched.
The PA1 level with CC2E cleared remains a bench question.

HardFault enters an assembly stub that restores MSP from `_stack_start` before
using the stack. Diagnostics are guarded against recursive panics; a busy
logger can lose the message.

## Simulation coverage

The injected undefined instruction escalates to HardFault, because UsageFault
is disabled, as on hardware. The scenarios do not provoke a real stack
overflow. The HardFault test jumps to the handler with an exhausted MSP; it
exercises the handler code, not CPU exception entry.

The real stack-overflow path (flip-link to HardFault with invalid MSP, then
our MSP reload) is verified only by the static machine-code check and needs a
hardware test. The release hardware build is checked statically, not simulated.
Neither test establishes physical fan stop behavior.

## Known limits

A lost TIM4 tick, a spinning task or a core lockup closes the fan clock gate within the
deadline. A blocked logger, or any other critical section that does not end, no longer holds off
the interrupt stop and the brake: critical sections leave the deadline interrupt enabled. Only
PRIMASK and a processor that executes nothing leave the gate alone.
The default defmt-rtt mode without a host is non-blocking. Physical stop behaviour
remains unverified; see [SUPERVISOR_DEADLINE.md](SUPERVISOR_DEADLINE.md).

## Debug halts on 3H

A probe halts the core briefly when it attaches, reads or writes memory, or detaches. The supervisor
deadline on TIM4 would keep counting through such a halt, and the next run of the core would take the
missed-deadline stop, which after the healthy mark halts the firmware. Hardware builds therefore set `DBGMCU_APB1_FZ` for TIM2 and TIM4 first thing in `main`
(`board_3h::debug_halt`): both stop while the core is halted, so a debug halt is invisible to the
supervisor and to Embassy time. The fan clock (TIM5) and the buzzer (TIM8) keep running. Without a
debugger the bits have no effect. A probe that halts the core before `main` has run (for example,
right after a power-on) can still trip the deadline once.

The freeze alone does not hold: attaching to the running firmware with probe-rs 0.32 through an
ST-Link V2 clears `DBGMCU_APB1_FZ`, as observed on the bench. The halt would then trip the deadline and
leave the firmware in its fault stop (fan off, panel frozen, UART silent) until a reset. So a missed
deadline is also checked against `DHCSR.C_DEBUGEN` (`debug_halt::debugger_attached`): while a probe
has enabled halting debug, the miss counts as a debug halt, the freeze is set again and the deadline
restarts (`sup_tick::recover_debug_halt`); the fan clock, gated by the deadline counter, runs again
with it. Only a probe sets `C_DEBUGEN` and only a power-on clears it, so a unit without a probe keeps
the supervisor unchanged. After a probe was attached the supervisor stays lenient until the next
power-on; a bench unit that matters for a safety test is power-cycled first.
