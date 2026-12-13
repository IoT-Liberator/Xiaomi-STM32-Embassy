# Boot-attempt stage (decision D3, WP-2.1c part 1)

The stock bootloader starts any image whose CRC is right and opens no update window by itself
([STOCK_BOOTLOADER.md §4, §5.1](STOCK_BOOTLOADER.md)). An application that returns from its reset entry with the
bootloader's vector table and SysTick interrupt restored gets the bootloader's normal update window (about 20 s,
100 polls on the link), after which the bootloader resets. The stage uses that: after three starts in a row that did
not reach the healthy mark, the fourth start hands control back to the bootloader. It writes no flash.

## The record

One word in the last 16 bytes of RAM (`board_3h::boot_attempt`, `RECORD_ADDR = 0x2003FFF0`; the other 12 bytes are
reserved). `memory.x` ends the linked RAM region 16 bytes early, so no section, no stack and no RAM initialisation
touches them. The word holds a 16-bit signature, the count and the complement of the count; only counts 0 to 3 are
valid. Every update is a single store, so a reset cannot leave a half-written record. Any other value reads as "no
record". Power-on contents can match by chance (4 values of 2^32, one of which means "return to the loader"); the cost
of that case is one 20 s window with the fan off before a normal start.

The bootloader's own stack and data are in the lowest 2 KiB of RAM (its initial stack pointer, read from the owner's
capture, is below `0x20000800`); the emulator test below checks that it leaves the record alone on both of its paths.

## The stage

First code of the reset entry (`__early_reset`, `app-3h/src/startup.rs`), after `cpsid i`. It uses r0–r3 only, no
stack and no call, so the bootloader's stack pointer, link register and callee-saved registers are intact if it returns.
`board_3h::boot_attempt::on_boot` is the same decision as a host-testable function:

| Record at entry | Stage does | Record afterwards |
|---|---|---|
| none | starts the firmware | count 1 |
| count 0, 1 or 2 | starts the firmware | count + 1 |
| count 3 | sets `VTOR = 0x08000000`, sets the SysTick interrupt enable bit, unmasks interrupts, returns to the bootloader | count 0 |

The count is cleared on the way back, so the reset at the end of the window is followed by three new attempts. A
device that keeps resetting therefore offers a 20 s update window after every third start.

## The healthy mark

`app-3h/src/healthy.rs`: the supervisor counts every pass that fed its deadline timer. A thread-mode task looks at
that counter every 500 ms and writes count 0 once six consecutive slices each saw progress
(`boot_attempt::HealthyGate`, host-tested), about 3 s after the start. Both numbers are placeholders without bench
data. The mark therefore needs positive evidence that the supervisor runs; a supervisor that never started (and so
never armed its deadline) is not marked healthy. Once the first pass has armed the deadline, a later stall ends in the
fault stop ([SUPERVISOR_DEADLINE.md](SUPERVISOR_DEADLINE.md)). The mark also needs an answer from the host: an
acknowledged MIIO line or poll (`Front::host_acknowledged`). An image that cannot talk to the ESP32 must
not clear its attempts, because the stock ESP32 can only replace it through the loader window. Without any answer for
`HOST_ANSWER_BOUND` (60 s) after the start the firmware stops the fan and resets, a counted unhealthy attempt; the
third one hands control to the loader window. The purifier still runs during those 60 s (S4), and once the host has
answered, later link loss changes nothing (the last settings stay). The stock MCU behaves similarly but faster: it
resets a few seconds after an unacknowledged `model`. If the thread-mode executor or the time driver does not run, the
mark is never written and the device ends up in the window after the third reset: the safe direction.

## Faults before the healthy mark

Owner decision of 2026-11-13: a fault before the healthy mark stops the fan clock and then requests a system reset;
a fault after the mark stops the fan clock and halts until power cycle (decision of 2026-11-12, unchanged). Every
run-time fault path (panic, HardFault, NMI and unexpected interrupts, a missed supervisor deadline) ends in the same
tail (`app-3h/src/fault.rs`): interrupts masked, stop, diagnostics, stop again, then one read of the record and
`board_3h::boot_attempt::after_fault` (pure, host-tested):

| Record when the handler reads it | Handler does |
|---|---|
| count 1, 2 or 3 (a counted start, not marked) | system reset request; the record is left as it is |
| count 0 (marked healthy, or a requested update hand-over) | halts, repeating the stop |
| no valid record | halts: the state of this start cannot be established, so the earlier confirmed policy applies |

The mark is one word store and the handler reads one word, so a fault at the moment of the mark sees either side.
The reset itself returns TIM5 and the GPIO ports to their reset state (fan clock pin and PC2 float, as at power-on).

The start-up-only table's fault entry (`__early_fault`, [HANDOFF.md](HANDOFF.md)) requests the same reset without
using RAM or the stack: a fault that early is before the mark by construction, and no driver exists yet.

With a fault in every start, the sequence is: three starts, then the bootloader's 20 s window, then again from the
beginning, for as long as the device has power. Nothing limits the number of such cycles. Each of the three starts
runs the normal firmware until its fault, so each may start the fan and stop it again; the mark comes about 3 s after
the start at the earliest (six consecutive 500 ms slices with supervisor progress; a slice without progress restarts
the count, so 3 s is the nominal time, not a bound). Door and stall supervision apply in each start as usual; a motor
fault latched in one start is not remembered by the next (it is not remembered across a power cycle either).

## What this does not cover

- **A start that stops making progress without reaching a fault handler's reset.** Examples: a spin with PRIMASK set
  before the supervisor's deadline is armed; a logger that blocks inside a fault handler's diagnostics (the clock is
  stopped first, the reset is never requested; with the default non-blocking RTT mode this needs an attached host in
  blocking mode); a second fault inside a handler (lockup). No watchdog may run (S3), so such a start stays where it
  is until power cycle, the count does not advance and the window is not offered.
- **A fault before the stage has stored the count** (an NMI in the first instructions of the reset entry) resets
  without advancing the count; if it recurs every time, the device resets in a loop that never offers the window and
  never drives anything. Before this change it parked. Likewise a fault in the few instructions of the return path,
  after the count was cleared and before the bootloader's table is selected, costs that window.
- **A fault during the update entry.** The entry clears the count before its flash operations
  ([UPDATE_ENTRY.md](UPDATE_ENTRY.md)), so a fault there halts, also when the request came before the mark. After a
  power cycle the bootloader opens its window if the flag sector is erased or the flag is set.
- **A firmware that reaches the mark and is still unusable** (for example a broken link task): the mark only says that
  the supervisor fed its deadline for three seconds.
- **Requests pending at the return.** The stage unmasks interrupts with the bootloader's table selected again, so a
  request left pending on one of the bootloader's four lines is served by the bootloader's own handler. The emulator
  test runs the real handlers for SysTick during the window; a request pending on an external line at that instant is
  not modelled.
- **RAM retention is assumed, not measured.** That SRAM keeps its contents over a system reset is the documented
  behaviour of the part; that the record survives the real bootloader is shown in the emulator only.
- **Development side effect:** a panic within 3 s logs first, then resets instead of halting. Three probe resets within three seconds of each start make the fourth start sit in the
  bootloader's window for about 20 s.
- SWD stays the fallback (D3).

## Tests


- Host: `board-3h` unit tests for `encode`/`decode`/`on_boot` (every count and complement byte) and `HealthyGate`.
- `cargo xtask faults` (static, release image): the reset entry consists only of instructions from an allowlist with
  registers r0–r3 (no stack pointer write, no push/pop, no call, no `bx` other than the final `bx lr`); `cpsid i`
  first; branches land only on instruction starts and never on the return; one branch to the runtime's reset code; `cpsie i` directly before the single, final `bx lr`. Unit tests
  reject stack-pointer writes, push/pop, calls, other `bx` forms, `cbz`, `it` blocks, high registers and a misplaced return.
- `sim/stock-bootloader/tests/test_boot_attempt.py::test_stage_follows_the_host_model` (needs only a packed image, runs
  in `rust.yml`): the stage's machine code is executed for each record class; the record afterwards, the complete list
  of memory writes, PRIMASK, and on return SP, r4–r11, VTOR and the SysTick control value are checked.
- Same file, with the private bundle (skips without it), unmodified stock bootloader:
  the bootloader leaves the 16 bytes alone on the direct hand-off and across a full silent window and reset; three
  starts without the mark, then the fourth returns and the bootloader runs its full window (100 polls, its own flag
  handling, reset), with no flash operation and no RAM write below `0x20001000` from our code, and the next start
  counts 1 again; an image offered in that window is received, installed and entered.
- Renode `bootattempt.robot`: a fresh start counts 1 and is marked after about 3 s (not before 2.5 s); a count of 2
  becomes 3, then 0; a damaged record is a fresh start; with a count of 3 and a stand-in loader, control is back in
  the stand-in with its stack pointer, the bootloader's table selected, SysTick interrupt on, interrupts unmasked, the
  record cleared, the fan clock never started and the hand-off state not cleaned up.
- Mutants: `mutant-boot-attempt-never-returns` must fail the return test; `mutant-healthy-never-marked` must fail the
  two tests that wait for the mark.

- Faults before the mark, host: `after_fault` for every count and complement byte, and that a start which faults
  every time reaches the return to the loader after at most three starts.
- Faults before the mark, `sim/stock-bootloader/tests/test_fault_reset.py`: the start-up table's five fault entries
  write only the reset request (packed image only, runs in `rust.yml`). With the private bundle, under the unmodified
  stock bootloader: the run-time NMI and HardFault handlers, entered with the fan timer running and a count of 1, 2
  or 3, clear the channel enable and the counter enable before the reset request and write no flash; with a count of 0
  or a damaged record they repeat the stop and request no reset; three faulting starts in a row (the record is the
  one the stage wrote, RAM kept over each reset) are followed by a fourth start that returns to the bootloader, which
  runs its full window and resets, and the next start counts 1. The handlers are entered by setting the program
  counter after the firmware selected its run-time table; exception entry itself is not exercised.
- Faults before the mark, Renode `fault.robot` (both stop variants): a panic, an undefined instruction, an unexpected
  interrupt, a supervisor panic, a supervisor stall and a critical-section stall 1 s after the start each end with the
  fan clock at 0 within 50 ms, a reset request and the count unchanged; three faulting starts through the stand-in
  loader count 1, 2, 3 and the fourth returns to the stand-in; a fault with a damaged record halts; all earlier fault
  tests now inject after the mark and also require that no reset was requested. Renode cannot show that the stop
  came before the reset (the reset clears the timer and the fan model); the emulator test above shows the order.
- Mutants: `mutant-fault-always-halts` must fail the seven tests that expect the reset; `mutant-fault-always-resets`
  must fail the after-mark tests and the damaged-record test. Both features are refused in a build without `sim`.
  The emulator oracle was checked once by hand against images built with the fan stop removed and with each of the
  two decisions forced; those runs are not part of any gate.

Not tested anywhere: a supervisor that never starts in the real firmware (covered by the host test of the gate only);
a fault raised by the processor before RAM is initialised (the entry's code is executed in the emulator, the exception
is not raised); a fault exactly at the mark's store, inside the deadline handler or during the update entry; a blocked
logger in a handler before the mark; SRAM retention, the reset request and the real bootloader on hardware.

## Review record

Orchestrator review plus one independent Codex review (static; it ran the board and xtask host tests, not the
emulator or Renode). Its verdict was "merge after fixes"; applied: the record became one word written with a single
store (it was two words, and a reset between the two stores discarded the count); counts above the limit are not a
record; the healthy mark requires supervisor progress in every slice instead of elapsed time alone; the static check
of the reset entry became an allowlist. A second pass of the same reviewer confirmed the first finding closed and the
others closed as far as simulation can, and found that a branch could still land inside a wide instruction or on the
return; the check now refuses both. Its remaining points are listed under "What this does not cover".

A requested update hand-over marks the boot healthy once the mode flag reads back as written and the flash reported no error, giving the next image its full attempt count. If the flag write fails, the restart stays a counted attempt, so repeated failures still reach the loader window.

Faults before the healthy mark (WP-2.1d): orchestrator review plus one independent Codex review (static only; it ran
no tests). Verdict "merge after fixes". Applied: the emulator's stop oracle (it accepted a single write with bit 0
clear and the timer was never running; it now starts from a running timer and requires channel enable and counter
enable cleared before the reset request and never set again); the wording of the 3 s figure and of what a hang does.
Not changed, documented above instead: a fault before the count is stored, a fault during the update entry, and
diagnostics before the reset request. Found by the orchestrator while checking the oracle by hand: the two new mutant
features were missing from the guard that refuses mutants in a build without `sim`; added.
