# 3H boot attempts and recovery

The stock bootloader starts any image whose CRC is right and opens no update window by itself
([STOCK_BOOTLOADER.md §4, §5.1](STOCK_BOOTLOADER.md)). An application that returns from its reset entry with the
bootloader's vector table and SysTick interrupt restored gets the bootloader's normal update window (about 20 s,
100 polls on the link), after which the bootloader resets. The stage uses that: after three starts in a row that did
not reach the healthy mark, the fourth start hands control back to the bootloader. It writes no flash.

## The record

The [attempt record](../mcu/boards/purifier-boards/src/boot/boot_attempt.rs)
occupies the first word of the last 16 bytes of RAM (`RECORD_ADDR = 0x2003FFF0`). The next three hold the
count of late stops with the mark of this run, the note for [`91:7`](MIIO_EXTENSIONS.md#last-stop) and the note of the run before. Each has a tag and a complement. `memory.x` ends the linked RAM region 16 bytes early, so no section, no stack and no RAM initialisation
touches them. The word holds a 16-bit signature, the count and the complement of the count; only counts 0 to 3 are
valid. Every update is a single store, so a reset cannot leave a half-written record. Any other value reads as "no
record". Power-on contents can match by chance (4 values of 2^32, one of which means "return to the loader"); the cost
of that case is one 20 s window with the fan off before a normal start.

The bootloader's own stack and data are in the lowest 2 KiB of RAM (its initial stack pointer, read from the local
capture, is below `0x20000800`); the emulator test below checks that it leaves the record alone on both of its paths.

## The stage

First code of the reset entry (`__early_reset`, `purifier/src/boot/slot_entry.rs`), after `cpsid i`. It uses r0–r3 only, no
stack and no call, so the bootloader's stack pointer, link register and callee-saved registers are intact if it returns.
`purifier_boards::boot_attempt::on_boot` is the same decision as a host-testable function:

| Record at entry | Stage does | Record afterwards |
|---|---|---|
| none | starts the firmware | count 1 |
| count 0, 1 or 2 | starts the firmware | count + 1 |
| count 3 | sets `VTOR = 0x08000000`, sets the SysTick interrupt enable bit, unmasks interrupts, returns to the bootloader | count 0 |

The count is cleared on the way back, so the reset at the end of the window is followed by three new attempts. A
device that keeps resetting therefore offers a 20 s update window after every third start.

## The healthy mark

`purifier/src/health.rs`: the supervisor counts every pass that fed its deadline timer. A thread-mode task looks at
that counter every 500 ms and writes count 0 once six consecutive slices each saw progress
(`boot_attempt::HealthyGate`, host-tested), about 3 s after the start. Both numbers are placeholders without bench
data. The mark therefore needs positive evidence that the supervisor runs; a supervisor that never started (and so
never armed its deadline) is not marked healthy. Once the first pass has armed the deadline, a later stall ends in the
fault stop ([SUPERVISOR_DEADLINE.md](SUPERVISOR_DEADLINE.md)). The mark also needs an answer from the host: an
acknowledged MIIO line or poll (`Front::host_acknowledged`). An image that cannot talk to the ESP32 must
not clear its attempts, because the stock ESP32 can only replace it through the loader window. Without any answer for
`HOST_ANSWER_BOUND` (60 s) after the start the firmware stops the fan and resets, a counted unhealthy attempt; the
fourth start hands control to the loader window. The purifier still runs during those 60 s, and once the host has
answered, later link loss changes nothing (the last settings stay). The stock MCU behaves similarly but faster: it
resets a few seconds after an unacknowledged `model`. If the thread-mode executor or the time driver does not run, the
mark is never written and the device ends up in the window after the third reset: the safe direction.

## Faults

A fault stops the fan clock and then requests a system reset. Every
run-time fault path (panic, HardFault, NMI and unexpected interrupts, a missed supervisor deadline) ends in the same
tail (`purifier/src/boot/fault.rs`): interrupts masked, stop, diagnostics, stop again, then one read of the record and
`purifier_boards::boot_attempt::after_fault` (pure, host-tested):

| Record when the handler reads it | Handler does |
|---|---|
| count 0 to 3 | system reset request; the record is left as it is |
| no valid record | halts, repeating the stop: there is nothing to count with |

The next start judges the stop before RAM is initialised (`boot_attempt::may_run`). If the run before had its mark and
ended in a panic, a fault, a missed deadline or a watchdog reset, it is a late stop. The third one leaves everything in
reset and stays there until a power cycle, whose reset flags clear all counts. Ten minutes after the mark the count is
cleared. A latched motor fault is kept in the note and restored, so that a restart does not clear it.

The mark is one word store and the handler reads one word, so a fault at the moment of the mark sees either side.
The reset itself returns TIM5 and the GPIO ports to their reset state (fan clock pin and PC2 float, as at power-on).

The start-up-only table's fault entry (`__early_fault`, [HANDOFF.md](HANDOFF.md)) requests the same reset without
using RAM or the stack: a fault that early is before the mark by construction, and no driver exists yet.

With a fault in every start, the sequence is: three starts, then the bootloader's 20 s window, then again from the
beginning, for as long as the device has power. Nothing limits the number of such cycles. Each of the three starts
runs the normal firmware until its fault, so each may start the fan and stop it again; the mark comes about 3 s after
the start at the earliest (six consecutive 500 ms slices with supervisor progress; a slice without progress restarts
the count, so 3 s is the nominal time, not a bound). Door and stall supervision apply in each start as usual; a latched
motor fault survives the reset and clears on a power cycle or local confirmation.

## What this does not cover

- **A hang before the watchdog runs.** It starts right after the clean-up of the loader's state, before RAM is
  initialised. A hang in the few instructions before that stays where it is until a power cycle. From then on a spin
  with PRIMASK set, a logger that blocks inside a fault handler and a second fault inside a handler all end in a
  watchdog reset. A system reset stops the watchdog, so it never runs in the loader's window.
- **A fault before the stage has stored the count** (an NMI in the first instructions of the reset entry) resets
  without advancing the count; if it recurs every time, the device resets in a loop that never offers the window and
  never drives anything. Likewise a fault in the few instructions of the return path,
  after the count was cleared and before the bootloader's table is selected, costs that window.
- **A fault during update entry.** A verified flag write clears the count.
  A fault before that mark uses the existing record. A fault or a hang after it resets into the update. Neither is a
  late stop.
  See [update entry](UPDATE_ENTRY.md) for flash failure and interruption behavior.
- **Failures after a successful start.** The healthy mark requires supervisor
  progress and a host answer. It cannot guarantee that either continues.
- **Requests pending at the return.** The stage unmasks interrupts with the bootloader's table selected again, so a
  request left pending on one of the bootloader's four lines is served by the bootloader's own handler. The emulator
  test runs the real handlers for SysTick during the window; a request pending on an external line at that instant is
  not modelled.
- **RAM retention is assumed, not measured.** That SRAM keeps its contents over a system reset is the documented
  behaviour of the part; that the record survives the real bootloader is shown in the emulator only.
- **Repeated probe resets.** Three probe resets within three seconds of each start make the fourth start sit in the
  bootloader's window for about 20 s.
- Hardware recovery through SWD is separate from application boot attempts.

## Tests

- [Host tests](../mcu/crates/purifier-core/src/boot.rs) cover `encode`/`decode`/`on_boot` (every count and complement byte) and `HealthyGate`.
- `cargo xtask faults` (static, release image): the reset entry consists only of instructions from an allowlist with
  registers r0–r3 (no stack pointer write, no push/pop, no call, no `bx` other than the final `bx lr`); `cpsid i`
  first; branches land only on instruction starts and never on the return; one branch to the runtime's reset code; `cpsie i` directly before the single, final `bx lr`. Unit tests
  reject stack-pointer writes, push/pop, calls, other `bx` forms, `cbz`, `it` blocks, high registers and a misplaced return.
- `sim/stock-bootloader/tests/test_boot_attempt.py::test_the_attempt_counter_rises_and_returns_to_the_loader_at_its_limit` (needs only a packed image, runs
  in `rust.yml`): the stage's machine code is executed for each record class; the record afterwards, the complete list
  of memory writes, PRIMASK, and on return SP, r4–r11, VTOR and the SysTick control value are checked.
- Same file, with the private bundle (skips without it), unmodified stock bootloader:
  the bootloader leaves the 16 bytes alone on the direct hand-off and across a full silent window and reset; three
  starts without the mark, then the fourth returns and the bootloader runs its full window (100 polls, its own flag
  handling, reset), with no flash operation and no RAM write below `0x20001000` from our code, and the next start
  counts 1 again; an image offered in that window is received, installed and entered.
- Simulation `boot_attempt.rs`: a fresh start counts 1 and is marked after about 3 s (not before 2.5 s); a count of 2
  becomes 3, then 0; a damaged record is a fresh start; with a count of 3 and a stand-in loader, control is back in
  the stand-in with its stack pointer, the bootloader's table selected, SysTick interrupt on, interrupts unmasked, the
  record cleared, the fan clock never started and the hand-off state not cleaned up.
- [Defects](../sim/cortexsim/defects/): `boot-attempt-never-returns` must fail the return test; `healthy-never-marked` must fail the
  two tests that wait for the mark.

- Faults before the mark, host: `after_fault` for every count and complement byte, and that a start which faults
  every time reaches the return to the loader after at most three starts.
- Faults before the mark, `sim/stock-bootloader/tests/test_fault_reset.py`: the start-up table's five fault entries
  write only the reset request (packed image only, runs in `rust.yml`). With the private bundle, under the unmodified
  stock bootloader: the run-time NMI and HardFault handlers, entered with the fan timer running and a count of 0 to
  3, clear the channel enable and the counter enable before the reset request and write no flash; with
  a damaged record they repeat the stop and request no reset; three faulting starts in a row (the record is the
  one the stage wrote, RAM kept over each reset) are followed by a fourth start that returns to the bootloader, which
  runs its full window and resets, and the next start counts 1. The handlers are entered by setting the program
  counter after the firmware selected its run-time table; exception entry itself is not exercised.
- Faults before the mark, simulation `fault_stop.rs`: a panic, an undefined instruction, an unexpected
  interrupt, a supervisor panic, a supervisor stall and a critical-section stall 1 s after the start each end with the
  fan clock at 0 within 50 ms, a reset request and the count unchanged; three faulting starts through the stand-in
  loader count 1, 2, 3 and the fourth returns to the stand-in; a fault with a damaged record halts. After the mark each fault
  ends in a reset as well. The recorded writes to the timer show that the handler stopped it before that.
- After the mark, simulation `restart.rs`, on all five models: a fault, a panic and a hang with and without interrupts
  start the firmware again twice in its mode and not a third time; a power cycle and ten good minutes clear the count;
  the latched motor fault outlives a restart. In `boards_with_update_loader.rs`, on all but the Elite, a hang in the
  hand-over does not count.
- Defects: `fault-always-halts` must fail the tests that expect the reset, `fault-always-resets` the damaged-record
  test. `late-stops-never-end`, `watchdog-asleep` and `latch-forgotten` must fail in `restart.rs`, `hand-over-counts` in
  `boards_with_update_loader.rs`.

## Limits of the boot tests

The host tests cover a supervisor that never starts. The emulator
executes the early fault code without reproducing every exception
before RAM initialization. Faults at the exact healthy-mark store,
an interrupted flash operation and a logger blocked inside a handler
remain outside that coverage. Device testing of normal updates does
not establish SRAM retention across every reset or recovery from each
of these faults.
