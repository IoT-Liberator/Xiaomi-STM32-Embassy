# 3H boot attempts and recovery

With a clear flag the [3H loader](bootloaders.md#4-boot-decision-flag--0)
checks the slots before entering the application. An application can
[return to the loader](bootloaders.md#51-entering-the-window-by-returning-from-the-app)
with the loader's vector table and SysTick interrupt restored. After
three consecutive starts without the healthy mark, the fourth start
returns this way without writing flash.

With a silent peer the loader polls 100 times and resets. The
[window test](../../sim/stock-bootloader/transfer.rs) allows 130–150 ms
between polls for the captured loader and expects 205 ms for the
stand-in with instantaneous transmission. Both are virtual times.
The [other OLED profiles](../apps/purifier/fault-stop.md#elite-4-4-pro-and-smartmi) use backup
registers. [3C and 4 Lite](../apps/purifier/fault-stop.md#3c-and-4-lite) retain a motor latch
without a loader recovery window.

## The record

The [loader contract](../../mcu/loaders/purifier.rs) reserves 16 bytes above
the stack through `Loader::call_record`. The [AC-M6-B01 board](../../mcu/boards/purifier/ac_m6_b01.rs)
selects `StartupSram` for runtime history. The [memory resolver](../../mcu/products/purifier/memory.rs)
places both records in the same four words at the top of SRAM.
The [linker generator](../../mcu/apps/purifier/build/linker.rs)
ends the linked RAM region at `0x2003FFF0` so startup, static data and
the stack leave the following words intact.

| Address | Contents |
| --- | --- |
| `0x2003FFF0` | [Attempt count](../../mcu/boards/purifier-boards/src/boot/call_record.rs) |
| `0x2003FFF4` | Late stops, saved power cancellation after a sustained door opening, healthy mark |
| `0x2003FFF8` | Step, first stop reason and motor latch for the current run |
| `0x2003FFFC` | Previous run's note, reported through [`91:7`](../protocols/service-91/README.md#last-stop) |

Each word has a tag and a complement. The first holds a 16-bit signature, the count and its
complement. Only counts from 0 to 3 are valid. A single aligned store updates the attempt word. Any other value reads as
"no record". Four of the 2³² possible power-on values match. One of them
causes a loader window with the fan off before a normal start.

The bootloader's own stack and data are in the lowest 2 KiB of RAM (its initial stack pointer
is below `0x20000800`). The emulator test checks that both loader paths leave the record intact.

## Motor history and power loss

The entry ABI fixes where an attempt can be counted before startup. The
[call entry](../../mcu/apps/purifier/src/boot/slot_entry.rs) needs an aligned
word accessible without a stack. On the four current OLED boards with
[reset entry](../../mcu/boards/purifier-boards/src/boot/reset_entry.rs),
[backup registers 9 and 10](../../mcu/boards/purifier-boards/src/boot/retained_state/backup_registers.rs)
hold the count. The board selects the history store independently of its
loader and motor fault policy.

On a warm restart both adapters keep the motor latch, the contact stop
and the last diagnostic note. A cold reset releases the stall latch and
clears late stops. The [recovery policy](../../mcu/products/purifier/boot.rs)
discards [SRAM history](../../mcu/boards/purifier-boards/src/boot/retained_state/ram.rs)
on power loss or brownout. A main power reset can leave the
[backup domain](../../mcu/boards/purifier-boards/src/boot/retained_state/backup_registers.rs)
powered. Its last note and contact cancellation stay valid if they survive.
This prevents a stale EEPROM power request from restarting the fan.

The [build selector test](../../mcu/boards/purifier-boards/tests/boot.rs)
varies the lifetime of those records and checks the loader, update and
image selectors. It does not assume that another RAM layout is safe.

## The stage

The [reset entry](../../mcu/apps/purifier/src/boot/slot_entry.rs) checks the attempt word immediately after `cpsid i`. It uses r0–r3 only, no
stack and no call, so the bootloader's stack pointer, link register and callee-saved registers are intact if it returns.
`purifier_core::boot::on_boot` models the decision for host tests.

| Record at entry | Stage does | Record afterwards |
|---|---|---|
| none | starts the firmware | count 1 |
| count 0, 1 or 2 | starts the firmware | count + 1 |
| count 3 | sets `VTOR = 0x08000000`, sets the SysTick interrupt enable bit, unmasks interrupts, returns to the bootloader | count 0 |

Clearing the count on return gives the application three new attempts after the loader resets.

## The healthy mark

The supervisor counts successful deadline feeds. A [thread-mode task](../../mcu/apps/purifier/src/health.rs) looks at
that counter every 500 ms and writes count 0 once six consecutive slices each saw progress
(`purifier_core::boot::HealthyGate`, host-tested). Six such slices take
about 3 s. That timing still needs bench verification. A supervisor that
never starts supplies no progress and leaves the mark unwritten. Once the initial feed has armed the deadline, a later stall ends in the
[fault stop](../apps/purifier/motor-deadlines.md). The same gate
qualifies all OLED models, including with a silent or absent radio. Local
controls and the motor supervisor keep running after an unanswered boot.
A silent radio does not consume boot attempts or open a loader window.
If the thread-mode executor or time driver does not run, the mark stays
unwritten and actual resets still count toward recovery.

## Faults

The [shared fault path](../../mcu/boards/purifier-boards/src/boot/retained_state/mod.rs)
masks interrupts and stops the fan clock and buzzer. It records the first reason before [diagnostics](../../mcu/apps/purifier/src/boot/fault.rs).
A nested fault or an interrupted critical section skips the logger.
The shared path then reads the attempt word once. [`after_fault`](../../mcu/crates/purifier-core/src/boot.rs)
decides whether to reset.

| Record when the handler reads it | Handler does |
|---|---|
| count 0 to 3 | Requests a system reset and leaves the record intact |
| no valid record | Repeats the stop without resetting because there is no usable count |

On the next start [`retained_state::prepare_called_start`](../../mcu/boards/purifier-boards/src/boot/retained_state/mod.rs)
checks the stop before RAM is initialised. If the previous run had its mark and
ended in a panic, a fault, a missed deadline or a watchdog reset, it is a late stop. The third one leaves everything in
reset and waits for a power cycle. A power-on reset clears the late-stop count and latch. Ten minutes after the mark the count is
cleared. A latched motor fault is kept in the note and restored, so that a restart does not clear it.

[`mark_healthy`](../../mcu/boards/purifier-boards/src/boot/retained_state/ram.rs) writes the healthy bit
in the late-stop word before clearing the separate attempt word. A fault
between the two stores can therefore leave both a healthy bit and a
nonzero attempt count. The tests below do not inject this interleaving.
The reset itself returns TIM5 and the GPIO ports to their reset state (fan clock pin and PC2 float, as at power-on).

The [early fault entry](handoff.md#the-start-up-vector-table) requests the
same reset without using RAM or the stack. No driver exists at that stage.

If each counted start faults before the mark, the fourth returns to the loader.
Without an update this cycle can repeat indefinitely. Each counted start
runs normal firmware until the fault and may start the fan. The earliest
healthy mark is about 3 s after startup. Door and stall supervision apply
to every start. A latched motor fault survives the reset and clears on a
power cycle or local confirmation.

## What this does not cover

- **A hang before the watchdog runs.** It starts right after the clean-up of the loader's state, before RAM is
  initialised. A hang in the few instructions before that stays where it is until a power cycle. From then on a spin
  with PRIMASK set, a logger that blocks inside a fault handler and a second fault inside a handler all end in a
  watchdog reset. A system reset stops the watchdog, so it never runs in the loader's window.
- **A fault before the stage has stored the count** (an NMI in the first instructions of the reset entry) resets
  without advancing the count. If the fault recurs on every start, the device
  resets in a loop without driving the fan or offering an update window. Likewise a fault in the few instructions of the return path,
  after the count was cleared and before the bootloader's table is selected, costs that window.
- **A fault during update entry.** A verified flag write clears the count.
  A fault before that mark uses the existing record. A fault or a hang after it resets into the update. Neither is a
  late stop.
  See [update entry](update-entry.md) for flash failure and interruption behavior.
- **Failures after a successful start.** The healthy mark records prior supervisor
  progress. The deadline and watchdog continue to detect later stalls.
- **Requests pending at the return.** The stage unmasks interrupts with the bootloader's table selected again, so a
  request left pending on one of the bootloader's four lines is served by the bootloader's own handler. The emulator
  test runs the loader's SysTick handlers during the window. It does not
  model an external request pending at that instant.
- **RAM retention.** The part documents SRAM retention over system reset.
  The test checks preservation by the captured loader only in simulation.
- **Repeated probe resets.** Resetting three counted starts before the
  healthy mark can put the fourth start in the loader's update window.
- Hardware recovery through SWD is separate from application boot attempts.

## Tests

- [Host tests](../../mcu/crates/purifier-core/src/boot.rs) cover `encode`/`decode`/`on_boot` (every count and complement byte) and `HealthyGate`.
- `cargo xtask faults --board mb3` inspects the release ELF. The reset entry starts
  with `cpsid i` and uses only permitted instructions and registers r0–r3.
  There are no stack pointer writes, push/pop operations or calls. Branches
  land on instruction starts and skip the return instruction. A single
  branch targets the runtime reset code. The only `bx` is the final `bx lr`,
  immediately after `cpsie i`. Unit tests
  reject stack-pointer writes, push/pop, calls, other `bx` forms, `cbz`, `it` blocks, high registers and a misplaced return.
- [Isolated attempts](../../sim/stock-bootloader/application/attempts.rs)
  run in the MCU workflow with a packed image. The test checks the
  resulting count, stores and PRIMASK. For a return it also checks SP,
  r4–r11, VTOR and SysTick.
- The same file has cases for the [captured loader](../../sim/stock-bootloader/README.md#private-capture).
  These require explicit selection and a local flash image. They compare
  the retained bytes before and after direct handoff and a silent window.
  After three counted starts, the fourth returns. The test observes the
  cleared count at the first poll, 100 polls without an offer and the
  loader's own flag writes before reset. The next entry counts 1 again.
  A separate case checks reception, installation and entry with an offer.
- [Application scenarios](../../sim/cortexsim/tests/boot_attempt.rs) check
  when a fresh or repeated attempt is marked healthy, how damaged records
  are handled and that the 3H runs for more than 60 s without a host answer.
  A [shared startup scenario](../../sim/cortexsim/tests/startup.rs) checks that
  every OLED qualifies and that a local power action and the door interlock
  still work after 60 s of silence. With a count of 3,
  a synthetic loader regains control with its stack, vector table,
  SysTick interrupt and unmasked interrupts. The count is cleared before
  the application configures peripherals or starts the fan clock.
- Two [defects](../../sim/cortexsim/defects/) check the assertions.
  `boot-attempt-never-returns` must fail the return test. `healthy-never-marked`
  must fail the three tests that wait for the mark.

- Faults before the mark, host: `after_fault` for every count and complement byte, and that a start which faults
  every time reaches the return to the loader after at most three starts.
- For [faults before the mark](../../sim/stock-bootloader/application/faults.rs), the start-up table's five fault entries
  write only the reset request (packed image only, runs in `rust.yml`). With the private bundle, under the unmodified
  stock bootloader: the run-time NMI and HardFault handlers, entered with the fan timer running and a count of 0 to
  3, clear the channel and counter enables before requesting reset and leave
  flash unchanged. With a damaged record they repeat the stop without
  requesting reset. Retaining RAM through three faulting starts causes the
  fourth to return to the loader. It runs the full update window and resets.
  The next start counts 1. The test enters the handlers by setting the program
  counter after vector selection, bypassing CPU exception entry.
- The [3H slot scenarios](../../sim/cortexsim/tests/fault_stop/slot.rs)
  start a fan, let it run and inject a panic, an undefined instruction,
  an unexpected interrupt, a supervisor panic, a supervisor stall or
  a critical-section stall before the healthy mark. Each case checks
  for a stopped clock within 50 ms, a reset request and an unchanged
  count. With a synthetic handoff, three faulting starts count 1, 2, 3
  and the fourth returns. A damaged record causes a halt. Tests after
  the mark check for a reset and inspect timer writes before it.
- After the mark, [restart scenarios](../../sim/cortexsim/tests/restart.rs) on
  all five OLED profiles inject a fault, a panic and hangs with and without
  interrupts. Two restarts resume the saved mode. The third stays stopped.
  A power cycle or ten good minutes clear the count. A latched motor fault
  survives a restart. The [handover scenarios](../../sim/cortexsim/tests/update/handover.rs)
  exclude a hang during handover from the count on all but Elite.
- Defects: `fault-always-halts` must fail the tests that expect the reset, `fault-always-resets` the damaged-record
  test. `late-stops-never-end`, `watchdog-asleep` and `latch-forgotten` must fail in `restart.rs`, `hand-over-counts` in
  `update/handover.rs`.

## Limits of the boot tests

The host tests cover a supervisor that never starts. The emulator
executes the early fault code without reproducing every exception
before RAM initialization. Faults between the healthy-mark stores,
an interrupted flash operation and a logger blocked inside a handler
remain outside that coverage. Device testing of normal updates does
not establish SRAM retention across every reset or recovery from each
of these faults.
