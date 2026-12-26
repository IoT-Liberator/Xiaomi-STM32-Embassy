# Fault handling by board

The [common supervisor](SUPERVISOR.md) handles expected conditions such as
an open door and a stalled fan. This page covers processor faults and
interrupt failures.

## After a stop, on all five

The [rule](../mcu/crates/purifier-core/src/boot.rs) is one for the five models:

- The fan stops first, and with it the ionizer, plasma and UV. Then the controller
  resets.
- The [3 s watchdog](../mcu/boards/purifier-boards/src/drivers/watchdog.rs) resets
  a stalled controller even when all interrupts are masked.
- Before the [healthy mark](BOOT_ATTEMPT.md) the start counts as failed.
- After it the firmware starts again in the saved mode. The third such stop keeps it
  stopped until a power cycle. Ten minutes of good running clear the count.
- A reset that the firmware wants does not count. Neither does whatever ends a run
  that stops for an update.
- A controller that stays stopped feeds its watchdog and does nothing else. It does
  not answer the host.

[`91:7`](MIIO_EXTENSIONS.md#last-stop) tells how the last run ended.

| | 3H | Elite, 4, 4 Pro, Smartmi |
|---|---|---|
| Failed starts, late stops, notes | Last 16 bytes of RAM | Backup registers |
| Mark | Supervisor progress and an answer of the host | Supervisor progress and a host answer, except Elite which receives updates itself |
| After three failed starts in a row | The loader's update window | [The loader](UPDATE_ENTRY.md#4-4-pro-and-smartmi). Elite: [stopped](UPDATE_ENTRY.md#elite) until a power cycle |
| Loss or delay of the motor task | [Hardware gate](SUPERVISOR_DEADLINE.md) after 20 ms, then a reset | Hardware gate after 20 ms, then a reset |
| Latched motor fault | Kept over a restart. Cleared at the panel or by a power cycle | Kept over a restart. Confirm on the panel, use the local power key or cycle mains power |

## Elite, 4, 4 Pro and Smartmi

The four share the [start code](../mcu/boards/purifier-boards/src/boot/start.rs). The
record is in backup data registers 9 and 10, the count of late stops in 11 and the
notes in 7, 8, 12 and 13. They survive a reset whatever the loader does with RAM. The
original firmware of the 4 Pro uses registers 1 and 2. A power cycle starts a new
count.

- The healthy mark comes after six slices of 500 ms in which both executors ran.
- The watchdog runs from the first instructions on. The [motor deadline](SUPERVISOR_DEADLINE.md) protects the fan independently.
  Only a thread-mode task that sees supervisor progress feeds the watchdog.
- Before RAM is initialised the code masks interrupts, selects its own stack and
  switches off SysTick and every interrupt line. On 4 Pro it also puts the clock, DMA
  and peripherals back to reset. What the loaders leave behind is not known, nor
  which pins of the other boards the Wi-Fi module depends on.

## 3H runtime

A panic, HardFault, NMI, or unhandled interrupt stops TIM5 channel 2 as the
first action of its handler, before diagnostics. The fault stop also silences the buzzer after the fan stop. A second fault before both
TIM5 writes complete can lock the core; the independent deadline still gates the fan clock. The handlers mask
interrupts and write the stop once before diagnostics. Repeated stop writes
start after diagnostics return. A blocking logger can prevent them, although
the clock is already stopped and interrupts are masked. The watchdog ends that. The
handler requests a system reset. Without a valid [record](BOOT_ATTEMPT.md) it halts
until a power cycle.
PC2 stays untouched.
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
hardware test.
Neither test establishes physical fan stop behavior.

## Known limits

A lost TIM4 tick, a spinning task or a core lockup closes the fan clock gate within the
deadline. A blocked logger, or any other critical section that does not end, does not hold off
the interrupt stop: critical sections leave the deadline interrupt enabled. Only
PRIMASK and a processor that executes nothing leave the gate alone.
The RTT log never blocks. Physical stop behaviour
remains unverified; see [SUPERVISOR_DEADLINE.md](SUPERVISOR_DEADLINE.md).

## Debug halts on 3H

A probe halts the core briefly when it attaches, reads or writes memory, or detaches. The supervisor
deadline on TIM4 would keep counting through such a halt, and the next run of the core would take the
missed-deadline stop. The firmware therefore sets `DBGMCU_APB1_FZ` for TIM2, TIM4 and the watchdog before it starts the watchdog
(`purifier_boards::debug_halt`): all three stop while the core is halted, so a debug halt is invisible to the
supervisor and to Embassy time. The fan clock (TIM5) and the buzzer (TIM8) keep running. Without a
debugger the bits have no effect. A probe that halts the core before `main` has run (for example,
right after a power-on) can still trip the deadline once.

The freeze alone does not hold: attaching to the running firmware with probe-rs 0.32 through an
ST-Link V2 clears `DBGMCU_APB1_FZ`, as observed on the bench. The halt would then trip the deadline and
restart the firmware. So a missed
deadline is also checked against `DHCSR.C_DEBUGEN` (`debug_halt::debugger_attached`): while a probe
has enabled halting debug, the miss counts as a debug halt, the freeze is set again and the deadline
restarts (`sup_tick::recover_debug_halt`); the fan clock, gated by the deadline counter, runs again
with it. While a probe is attached the freeze is also renewed every 500 ms, so that a halt does not end in a watchdog reset. Only a probe sets `C_DEBUGEN` and only a power-on clears it, so a unit without a probe keeps
the supervisor unchanged. After a probe was attached the supervisor stays lenient until the next
power-on; a bench unit that matters for a safety test is power-cycled first.
