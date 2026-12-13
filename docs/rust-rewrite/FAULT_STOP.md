# Fault stop

A panic, HardFault, NMI, or unhandled interrupt stops TIM5 channel 2 as the
first action of its handler, before diagnostics. The fault stop also silences the buzzer after the fan stop. A second fault before both
TIM5 writes complete can lock the core; the independent deadline still gates the fan clock. The handlers mask
interrupts and write the stop once before diagnostics. Repeated stop writes
start after diagnostics return; a blocking logger can prevent them, although
the clock is already stopped and interrupts are masked. Before the healthy mark the handler requests a system reset; afterwards it halts until power cycle
(owner decisions 2026-11-13 and 2026-11-12 respectively; see [BOOT_ATTEMPT.md](BOOT_ATTEMPT.md)).
The fan-brake build asserts PC2 before reset; reset releases it as the ports return to reset state
(PC2 floats, a bench item). The clock-only build leaves it untouched.
The PA1 level with CC2E cleared remains a bench question.

HardFault enters an assembly stub that restores MSP from `_stack_start` before
using the stack. Diagnostics are guarded against recursive panics; a busy
logger can lose the message.

## What the simulation does and does not show

Renode delivers the injected undefined instruction as UsageFault (-10),
without escalating it to HardFault as hardware does with UsageFault disabled.
It does not raise a bus fault below RAM, so a real stack overflow cannot be
simulated. The HardFault test jumps to the handler with an exhausted MSP; it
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

## Debug halts

A probe halts the core briefly when it attaches, reads or writes memory, or detaches. On the bench
(2026-12-04) the supervisor deadline on TIM4 kept counting through such a halt, and the next run of
the core took the missed-deadline stop, which after the healthy mark halts the firmware. Hardware
builds therefore set `DBGMCU_APB1_FZ` for TIM2 and TIM4 first thing in `main`
(`board_3h::debug_halt`): both stop while the core is halted, so a debug halt is invisible to the
supervisor and to Embassy time. The fan clock (TIM5) and the buzzer (TIM8) keep running. Without a
debugger the bits have no effect. A probe that halts the core before `main` has run (for example,
right after a power-on) can still trip the deadline once.

The freeze alone did not hold: on the bench (2026-12-11, probe-rs 0.32 through an ST-Link V2) an
attach to the running firmware left `DBGMCU_APB1_FZ` at 0, the halt tripped the deadline, and the
firmware sat in its fault stop (fan off, panel frozen, UART silent) until a reset. So a missed
deadline is also checked against `DHCSR.C_DEBUGEN` (`debug_halt::debugger_attached`): while a probe
has enabled halting debug, the miss counts as a debug halt, the freeze is set again and the deadline
restarts (`sup_tick::recover_debug_halt`); the fan clock, gated by the deadline counter, runs again
with it. Only a probe sets `C_DEBUGEN` and only a power-on clears it, so a unit without a probe keeps
the supervisor unchanged. After a probe was attached the supervisor stays lenient until the next
power-on; a bench unit that matters for a safety test is power-cycled first.

## Owner questions

1. Which logging transport, if any, should the hardware release build keep,
   given the RTT blocking-mode caveat?
