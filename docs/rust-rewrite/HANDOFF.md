# Startup after the stock bootloader

The hand-off state is described in [STOCK_BOOTLOADER.md §4.3](STOCK_BOOTLOADER.md#43-hand-off-to-the-application).
The bootloader selects the vector table at the head of the slot image (`VTOR = 0x0800C200`) and calls its reset
entry with interrupts enabled, four interrupt lines enabled, SysTick running, the system clock on PLL, several
peripherals and clocks enabled, and its own stack pointer.

## The start-up vector table

A request on one of the enabled lines can arrive before our first instruction. The table the bootloader selects is
therefore a start-up-only table (`app-3h/src/startup.rs`, section `.early_vectors`, region `EARLY` in `memory.x`):

| Entry | Stub | What it does |
|---|---|---|
| Reset | `__early_reset` | `cpsid i`, the boot-attempt stage, then the runtime's reset code (or a return to the loader) |
| SVCall, DebugMonitor, PendSV, SysTick, all 97 external lines | `__early_mask` | `cpsid i`, return |
| NMI and the four faults | `__early_fault` | `cpsid i`, request system reset, then park if not honoured |

The fault stub reads two flash literals and writes AIRCR to request reset; the mask stub touches no memory. A left-over request therefore does what the reset entry is about to do
anyway: it masks interrupts and resumes (PRIMASK is not part of the exception frame, so it stays set after the
return), and the request stays pending until the clean-up disables and clears every line. This holds wherever the
request arrives: while the bootloader executes its last instructions after selecting our table, or at our first
instruction.

The run-time vector table (`.vector_table` of `cortex-m-rt`) follows 512 bytes later, at `0x0800C400`. `main` selects
it as its first statement, when RAM is initialised, and unmasks interrupts as its last, when every driver exists and
every interrupt line has its priority. No run-time handler can run before RAM is initialised. `cortex-m-rt` is built
without `set-sp` and `set-vtor`: its reset code starts with `bl __pre_init`, which loads our stack pointer (the
bootloader does not) and jumps to the clean-up.

## The clean-up

`__pre_init` (assembly, `app-3h`) runs with interrupts masked since the reset entry and jumps to the clean-up
(`board_3h::handoff::sanitize`). The clean-up stops SysTick, clears its pending exception and
PendSV, disables and clears every implemented NVIC interrupt word and sets all interrupt priorities to zero. It enables
HSI and requests it as the system clock (only the switch field at first, so no bus prescaler changes while the
core still runs from the PLL), with bounded polling for readiness and the switch. Only after confirmation does it disable the external oscillator and PLLs,
restore the PLL configuration when the PLL has stopped, and set flash latency to
zero. If HSI does not become ready or the switch is not confirmed, the existing
oscillators and flash latency remain in place, the peripherals are still reset, and the firmware does not
start: `__pre_init` requests a system reset with interrupts masked. The boot attempt counted before it is kept, so
repeated failures end in the loader window after the attempt limit (BOOT_ATTEMPT.md). The core clock would be unknown, every timer
period derived from it wrong, and with all peripherals in reset nothing is driven (S7). An HSE or PLL that
fails to stop within the bound keeps its bypass or PLL configuration; the core is on HSI then and the
firmware starts. Clock interrupts are disabled and cleared.

The five peripheral reset registers are pulsed, then the peripheral clock enables
are restored to their RM0402 reset values. NVIC pending bits are cleared a second
time after peripheral reset. This order prevents a
peripheral from re-pending an interrupt after the final pending-bit clear. The clean-up returns with
interrupts masked; `main` unmasks them, after the runtime has initialised RAM.

Deliberately untouched: the backup domain (including RTC and backup registers), RCC_CSR, the watchdogs
(none is started), DBGMCU and the low-power clock enable registers. Also not restored: `PLLI2SCFGR`, `SSCGR`
and `DCKCFGR` (the measured hand-off state gives no sign that the bootloader changes them), and the system
control block apart from the SysTick and PendSV pending bits (system handler priorities, fault enables, MPU).
So this is a clean-up of the measured hand-off state, not a full reset.

Resetting GPIOA to GPIOC returns every pin to its reset state (floating input, except the debug pins). That
is the state the pins are in at every power-on until some code configures them, but what the fan driver does
with a floating clock input (PA1) or PC2 has not been measured: a bench item, together with the stop variants
(DRIVERS_DOOR_FAN.md).

The boot-attempt stage (decision D3, [BOOT_ATTEMPT.md](BOOT_ATTEMPT.md)) is the first code of `__early_reset` after
`cpsid i`, before the stack pointer is replaced: a return to the loader needs its stack, registers and link register
intact, and until `__pre_init` they are. It reads and writes two words at the top of RAM, outside the linked RAM
region; when it returns to the loader it also writes VTOR and the SysTick control register. The early fault stub also reads flash literals and writes AIRCR.

The emulator and Renode are not the device. The emulator does not model peripheral
reset or RCC reset effects. On the 3H's STM32 the stock bootloader hands over to this firmware (2026-12-11).

## Tests

- Board host tests pin interrupt coverage, peripheral reset masks and clock interrupt masks.
- `cargo xtask faults` (static, every build of the release image): the slot's table holds exactly the stubs above, the
  reset entry's first instruction is `cpsid i` and it branches to the runtime's reset code, whose first instruction is
  the call to `__pre_init`; the run-time table starts at `RUNTIME_BASE`. Unit tests refuse a run-time handler in any
  of the 113 positions, a missing mask, a different branch target and reset code that does something first.
- `sim/stock-bootloader/tests/test_packed_image.py::test_application_cleans_up_the_handoff_state` (private bundle; skips
  without it): the unmodified bootloader hands off to the packed hardware image; the test then single-steps our code and
  checks that the first instruction masks interrupts, that every register write happens with interrupts masked and the
  vector table is not changed before RAM initialisation, that only the top of
  our own stack is written during the clean-up, that interrupts are still masked when RAM initialisation starts, that
  no flash erase or program happens and no watchdog, backup-domain, RCC_CSR or flash key, status, control or option
  register is written (the flash access-control register is written once, with zero), and the end state: all NVIC lines
  disabled, pending bits cleared after the reset release, SysTick off, RCC_CFGR zero, HSI on, PLLs, HSE, bypass and clock
  security off, PLLCFGR at its reset value, RCC_CIR written, all five reset registers written with all ones and
  released, the five clock-enable registers at their reset values. The emulator answers "ready" and "switched" at once
  and does not model the effect of a peripheral reset, so this checks the writes, not the silicon. The first version of
  this test was run once against an image of the previous commit and failed there.
- `...::test_application_does_not_start_when_the_clock_switch_fails`: the same with a clock model that keeps reporting
  the PLL as system clock. The peripherals are reset, the PLL and flash latency are left alone, and the firmware
  requests a system reset with interrupts masked before RAM initialisation.
- `...::test_slot_vector_table_is_the_start_up_table` (needs only a packed image): one stub for all requests, one for
  all faults, the reset entry, zeros in the reserved positions; all within a few bytes of each other.
- Renode `handoff.robot`, three tests. (1) The hand-off state is written into the simulator before the first
  instruction (enabled lines, SysTick, USART enables); the firmware must start and keep the fan clock running, also when
  interrupt line 5 (RCC, for which this firmware has no handler, a stand-in for any left-over line) is raised 1 ms
  later. (2) A stand-in for the bootloader's last instructions (four no-ops, then the call through the slot's reset
  vector, in the bootloader's flash and on its own stack) is single-stepped; after two instructions the four DMA lines
  and line 5 assert their requests and keep them asserted. One request is taken at once through the slot's table;
  the test requires interrupts masked and thread mode four steps later, then a normal start. (3) The preset is
  visible, so the tests are not vacuous.
- Mutants: `mutant-handoff-not-cleaned` must fail tests 1 and 2 (it ends in the unhandled-interrupt fault stop);
  `mutant-early-irq-not-silenced` (the stub returns without masking) must fail test 2.

Renode 1.16.1 note: a request asserted before the simulated processor has started at all is taken, but no interrupt
is delivered afterwards, whatever the firmware does (observed with every variant of the stub). The second test
therefore starts the processor in the stand-in and raises the requests after two instructions, which is also what
happens on the device.

## Review record

Orchestrator review plus one independent Codex review (static; partial by its own statement: it could not run the
target build, the emulator or Renode, nor check every register against the reference manual). Applied from it:
interrupts stay masked until `main` instead of being unmasked before RAM initialisation; a failed clock switch stops
the start instead of continuing on an unknown clock, with an emulator test; interrupt priorities are zeroed and the
description is narrowed to what is restored; the emulator test checks the full reset pulses, the clock enables, the
flash latency write and RCC_CIR; the test description no longer claims that no flash register is written. Not
closable there: the window before the first instruction of `__pre_init`, and the pin levels after the GPIO reset.

A later adversarial Codex review (2026-11-13) rated that window high. It is closed by the start-up vector table
above; the pin levels after the GPIO reset remain a bench item.

The orchestrator changed the Codex worker's first version in three places: the deprecated `#[pre_init]` attribute was
replaced by the assembly entry, the clock switch changes only the switch field before the prescalers, and the Renode
test uses a line without a handler raised after start-up (a request pending at the first instruction, and the
bootloader's own DMA lines, cannot show the difference: see above).
