# Fault handling by board

The [common supervisor](motor-supervision.md) handles expected conditions such as
an open door and a stalled fan. This page covers processor faults and
interrupt failures.

## After a stop on the five OLED profiles

The five models share the [output stop and reset path](../../../mcu/boards/purifier-boards/src/boot/retained_state/mod.rs)
and the [boot and restart policy](../../../mcu/crates/purifier-core/src/boot.rs).

- The fan stops first, and with it the ionizer, plasma and UV. Then the controller
  requests a reset if its retained record allows one.
- The [watchdog](../../../mcu/boards/purifier-boards/src/drivers/watchdog.rs)
  has a nominal 3 s timeout during normal operation and can reset the
  controller with all interrupts masked. The [Elite receiver](../../../mcu/boards/purifier-boards/src/boot/receive.rs)
  extends it during updates to allow time for flash erasure.
- Before the [healthy mark](../../firmware/boot-attempt.md) the start counts as failed.
- After it the firmware starts again in the saved mode. The third such stop keeps it
  stopped until a power cycle. Ten minutes of good running clear the count.
- A reset that the firmware wants does not count. Neither does whatever ends a run
  that stops for an update.
- A controller that stays stopped feeds its watchdog and does nothing else. It does
  not answer the host.

[`91:7`](../../protocols/service-91/README.md#last-stop) tells how the last run ended.

| | 3H | Elite, 4, 4 Pro, Smartmi |
|---|---|---|
| Failed starts, late stops, notes | Last 16 bytes of RAM | Backup registers |
| Mark | Six consecutive slices with supervisor progress | Six consecutive slices with supervisor progress |
| After three failed starts in a row | The loader's update window | [The loader](../../firmware/update-entry.md#4-4-pro-and-smartmi). Elite: [stopped](../../firmware/update-entry.md#elite) until a power cycle |
| Loss or delay of the motor task | [Hardware gate](motor-deadlines.md) after 20 ms, then a reset | Hardware gate after 20 ms, then a reset |
| Latched motor fault | Kept over a restart. Cleared at the panel or by a power cycle | Kept over a restart. Confirm on the panel, use the local power key or cycle mains power |

## Elite, 4, 4 Pro and Smartmi

The four share the [start code](../../../mcu/boards/purifier-boards/src/boot/reset_entry.rs). The
record is in backup data registers 9 and 10, the count of late stops in 11 and the
notes in 7, 8, 12 and 13. Register 14 retains the motor fault latch. They survive a reset whatever the loader does with RAM. The
original firmware of the 4 Pro uses registers 1 and 2. A power cycle starts a new
count.

- The healthy mark requires six consecutive 500 ms slices with motor
  supervisor progress. The radio can remain silent.
- The watchdog runs from the first instructions on. The [motor deadline](motor-deadlines.md) protects the fan independently.
  During normal operation the [health task](../../../mcu/apps/purifier/src/health.rs)
  feeds the watchdog when it sees supervisor progress. Startup, update and
  the stopped state have their own feeds.
- The [reset entry](../../../mcu/boards/purifier-boards/src/boot/reset_entry.rs)
  begins with `cpsid i` and branches directly to the Rust runtime. The
  [linker](../../../mcu/apps/purifier/build.rs) routes the vector and ELF entry
  through the same instruction. The runtime selects its own stack and vector
  table before the preparation hook disables SysTick and all interrupt lines.
  An interrupt already taken **before** that first instruction remains the
  loader's responsibility. On 4, 4 Pro and Smartmi
  it switches to the internal oscillator and stops the PLL before changing
  its multiplier. On 4 Pro it also keeps PC8 high and resets DMA and the
  other peripherals. The [startup scenarios](../../../sim/cortexsim/tests/startup.rs)
  supply a synthetic initial state. The actual loader state and the Wi-Fi
  supply pins on the other boards remain unconfirmed.

## Runtime exceptions on OLED boards

A panic, HardFault, NMI, or unhandled interrupt stops the fan timer as the
first action of its handler, before diagnostics. The fault stop also silences the buzzer after the fan stop. A second fault before both
timer writes complete can lock the core. The independent deadline still gates the fan clock. The handlers mask
interrupts and write the stop once before diagnostics. Repeated stop writes
start after diagnostics return. A blocking logger can prevent them, although
the clock is already stopped and interrupts are masked. The watchdog ends that. The
handler requests a system reset. Without a valid [record](../../firmware/boot-attempt.md) it halts
until a power cycle.
On 3H, TIM5 channel 2 supplies the clock. PC2 stays untouched.
The PA1 level with CC2E cleared remains a bench question.

HardFault enters an assembly stub that restores MSP from `_stack_start` before
using the stack. The handler records the first cause before logging. A nested exception or
an interrupted critical section skips diagnostics to avoid re-entering the logger.

## 3C and 4 Lite

The [segment startup](../../../mcu/apps/purifier/src/runtime/cooperative/boot.rs)
maps 48 vectors into SRAM. SysTick, HardFault and unexpected interrupts
enter the same [stack reset stub](../../../mcu/apps/purifier/src/main.rs).
The [stop handler](../../../mcu/apps/purifier/src/runtime/cooperative/mod.rs) disables
the fan timer and stops feeding the independent watchdog. Each complete
loop pass normally refreshes both the 20 ms SysTick deadline and the nominal
200 ms watchdog. A masked interrupt prevents the SysTick stop. The watchdog
still resets the controller.

A watchdog reset always inhibits remote starting. On other warm starts the
controller requires an intact, clear latch word in SRAM. A cold start ignores
that word. The power request starts off. A latched motor requires a fresh
[local power press](controls.md#3c-and-4-lite) to restart. `91:7` reports
only the current reset cause. The original loader's use of SRAM is unknown.

The [protection scenarios](../../../sim/cortexsim/tests/segmented/protection.rs)
check the remapped vectors, inject an undefined instruction and interrupt
the loop with and without interrupt masking. They require a simulated
clock stop within 1 ms after the fault and within 21 ms for an unmasked
hang. The masked case checks watchdog reset. The tests also exercise
the retained latch with a synthetic restart. These bounds describe
simulated timer output. Physical stopping times remain unmeasured.

## Simulation coverage

The OLED [interrupt scenarios](../../../sim/cortexsim/tests/fault_stop.rs)
pend an unused interrupt before and after the healthy mark. The
transfer boards must stop the fan timer, request a software reset,
count the restart and report the fault through `91:7`. The [3H cases](../../../sim/cortexsim/tests/fault_stop/slot.rs)
inspect retained RAM and the fault log. The [buzzer tests](../../../sim/cortexsim/tests/buzzer.rs)
inject a fault with a damaged boot record to inspect the halted outputs.

The injected undefined instruction escalates to HardFault, because UsageFault
is disabled, as on hardware. The scenarios do not provoke a real stack
overflow. The 3H HardFault stack test enters the handler with an exhausted
MSP, bypassing CPU exception entry.

The real stack-overflow path (flip-link to HardFault with invalid MSP, then
our MSP reload) is verified only by the static machine-code check and needs a
hardware test.
Neither test establishes physical fan stop behavior.

## Known limits

On OLED boards a lost supervisor tick or a stalled motor executor leaves the fan clock
gate to close at the [deadline](motor-deadlines.md). A stalled thread
alone can leave the motor executor running until the watchdog resets the unit. A blocked logger, or any other critical section that does not end, does not hold off
the interrupt stop: critical sections leave the deadline interrupt enabled. If the CPU stalls, PRIMASK stays set or the timer interrupts are disabled,
the gate must stop the clock without a handler. Physical stop behaviour
remains unverified. See [the deadline tests](motor-deadlines.md).

## Debug halts on 3H

A probe halts the core briefly when it attaches, reads or writes memory, or detaches. The supervisor
deadline on TIM4 would keep counting through such a halt, and the next run of the core would take the
missed-deadline stop. The [3H watchdog startup](../../../mcu/boards/purifier-boards/src/drivers/watchdog.rs)
sets `DBGMCU_APB1_FZ` for TIM2, TIM4 and the watchdog before arming
the watchdog. [Runtime preparation](../../../mcu/boards/purifier-boards/src/boot/identity.rs)
repeats this step when it selects the slot's runtime vectors. Those three timers stop during a debug halt while
the fan clock (TIM5) and buzzer (TIM8) continue. The other four boards
set their [freeze bits](../../../mcu/boards/purifier-boards/src/drivers/debug_halt.rs)
when [starting the motor executor](../../../mcu/boards/purifier-boards/src/drivers/deadline.rs).

The freeze alone does not hold: attaching to the running firmware with probe-rs 0.32 through an
ST-Link V2 clears `DBGMCU_APB1_FZ`, as observed on the bench. The halt would then trip the deadline and
restart the firmware. So a missed
deadline is also checked against `DHCSR.C_DEBUGEN` (`debug_halt::debugger_attached`): while a probe
has enabled halting debug, the miss counts as a debug halt, the freeze is set again and the deadline
restarts (`supervisor_timer::recover_debug_halt`). The fan clock runs again
with the deadline counter. While a probe is attached the freeze is also renewed every 500 ms, so that a halt does not end in a watchdog reset. Only a probe sets `C_DEBUGEN` and only a power-on clears it, so a unit without a probe keeps
the supervisor unchanged. After a probe was attached the supervisor stays lenient until the next
power-on. Bench tests of the normal deadline require a power cycle after probe use.
