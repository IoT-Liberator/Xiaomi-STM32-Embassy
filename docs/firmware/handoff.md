# 3H startup after the stock bootloader

The [application scenarios](../simulation/README.md#where-does-the-bootloader-run) start
at the application vectors on all eight purifier profiles. This page follows
the 3H from a loader call. See [backup-register startup](../apps/purifier/fault-stop.md#elite-4-4-pro-and-smartmi)
for the other OLED profiles and [SRAM remapping](../apps/purifier/fault-stop.md#3c-and-4-lite)
for the segment panels.
The [3H loader observations](bootloaders.md#43-hand-off-to-the-application)
describe the inherited machine state.
The bootloader selects the vector table at the head of the slot image (`VTOR = 0x0800C200`) and calls its reset
entry with interrupts enabled, four interrupt lines enabled, SysTick running, the system clock on PLL, several
peripherals and clocks enabled, and its own stack pointer.

## The start-up vector table

A request on one of the enabled lines can arrive before our first instruction.
The [slot entry](../../mcu/apps/purifier/src/boot/slot_entry.rs) therefore places
a startup-only table in `.early_vectors`. The [linker generator](../../mcu/apps/purifier/build/linker.rs)
writes `memory.x` in the build output directory. It places this section in
`EARLY` using the [resolved layout](../../mcu/products/purifier/memory.rs).

| Address | Owner | Extent |
| --- | --- | --- |
| `0x0800C000` | [Native slot header](bootloaders.md#distribution-boundary) | 512 bytes, independent of the distribution envelope |
| `0x0800C200` | `EARLY` | 16 core vectors and 97 external vectors, 452 bytes rounded up to 512 for alignment |
| `0x0800C400` | `FLASH` | Runtime vectors and remaining program sections, up to 211,968 bytes |

The [processor profile](../../mcu/processors/stm32f412/mod.rs) determines the
interrupt count. Only the called entry needs the following early stubs.

| Entry | Stub | What it does |
|---|---|---|
| Reset | `__early_reset` | `cpsid i`, the boot-attempt stage, then the runtime's reset code (or a return to the loader) |
| SVCall, DebugMonitor, PendSV, SysTick, all 97 external lines | `__early_mask` | `cpsid i`, return |
| NMI and the four faults | `__early_fault` | `cpsid i`, request system reset, then park if not honoured |

The fault stub reads two flash literals and writes AIRCR to request reset.
The mask stub touches no memory. It masks interrupts and resumes execution.
PRIMASK stays set after return because it is outside the exception frame.
A pending request stays pending until cleanup disables and clears every
line. This applies both during the loader's final instructions after table
selection and at the application's first instruction.

[Runtime startup](../../mcu/apps/purifier/src/runtime/ports.rs) selects the
`cortex-m-rt` table after RAM initialisation. It unmasks interrupts after
driver setup, interrupt priority assignment and motor executor startup.
The 3H builds `cortex-m-rt` without `set-sp` and `set-vtor`. Its reset code
starts with `bl __pre_init`, which loads the application's stack pointer
and jumps to the cleanup routine.

## The clean-up

`__pre_init` runs with interrupts masked and jumps to
[`purifier_boards::handoff::sanitize`](../../mcu/boards/purifier-boards/src/boot/handoff.rs).
This routine stops SysTick, clears its pending exception and
PendSV, disables and clears every implemented NVIC interrupt word and sets all interrupt priorities to zero. It enables
HSI and requests it as the system clock (only the switch field at first, so no bus prescaler changes while the
core still runs from the PLL), with bounded polling for readiness and the switch. Only after confirmation does it disable the external oscillator and PLLs,
restore the PLL configuration when the PLL has stopped, and set flash latency to
zero. If HSI does not become ready or the switch is not confirmed, the existing
oscillators and flash latency remain in place, the peripherals are still reset, and the firmware does not
start. `__pre_init` requests a system reset with interrupts masked. The boot attempt counted before it is kept, so
repeated failures end in the loader window after the [attempt limit](boot-attempt.md). The core clock would be unknown, every timer
period derived from it wrong, and with all peripherals in reset nothing is driven. An HSE or PLL that
fails to stop within the bound keeps its bypass or PLL configuration.
The firmware starts with the core on HSI. Clock interrupts are disabled and cleared.

The five peripheral reset registers are pulsed, then the peripheral clock enables
are restored to their RM0402 reset values. NVIC pending bits are cleared a second
time after peripheral reset. This order prevents a
peripheral from re-pending an interrupt after the final pending-bit clear. The clean-up returns with
interrupts masked. `handoff_sanitize` then starts the [watchdog](../../mcu/boards/purifier-boards/src/drivers/watchdog.rs),
requests a reset on clock failure and otherwise checks the previous stop
before allowing normal RAM initialisation.

The cleanup preserves the backup domain (including RTC and backup
registers), RCC_CSR, the watchdogs during `sanitize` itself, DBGMCU
and the low-power clock enable registers. The observed handoff provides
no evidence of loader writes to `PLLI2SCFGR`, `SSCGR` or `DCKCFGR`, so
the cleanup leaves them unchanged. At this stage the system control
block only needs the SysTick and PendSV pending bits cleared.
Once the drivers are ready, [interrupt setup](../apps/purifier/motor-deadlines.md#interrupt-priorities)
also sets AIRCR.PRIGROUP and clears the inherited masks. System handler priorities,
fault enables and MPU configuration remain as the loader left them.

Resetting GPIOA to GPIOC returns every pin to its reset state (floating input, except the debug pins). That
is the state the pins are in at every power-on until some code configures them, but what the fan driver does
with a floating clock input (PA1) or PC2 has not been measured. Bench qualification also needs the stop variants
in the [fan driver](../drivers/motors/contacts-and-feedback.md).

The boot-attempt stage ([boot recovery](boot-attempt.md)) is the first code of `__early_reset` after
`cpsid i`, before the stack pointer is replaced: a return to the loader needs its stack, registers and link register
intact, and until `__pre_init` they are. It reads and writes the first word of the [reserved 16 bytes](boot-attempt.md#the-record)
at the top of RAM. Returning to the loader also writes VTOR and the SysTick control register. The early fault stub reads flash literals and writes AIRCR.

The [loader suite](../../sim/stock-bootloader/README.md) runs the linked startup code with modelled registers.
See [unit observations](../validation/units.md) for handoff on a physical 3H.

## Tests

- Board host tests pin interrupt coverage, peripheral reset masks and clock interrupt masks.
- `cargo xtask faults --board mb3` and `cargo xtask pack --board mb3` check the linked 3H image. The slot's table holds exactly the stubs above, the
  reset entry's first instruction is `cpsid i` and it branches to the runtime's reset code, whose first instruction is
  the call to `__pre_init`. The run-time table starts at `RUNTIME_BASE`. Unit tests refuse a run-time handler in any
  of the 113 positions, a missing mask, a different branch target and reset code that does something first.
- The [packed slot test](../../sim/stock-bootloader/application/slot.rs)
  `slot_vectors_reach_only_the_three_early_stubs` needs only the packed image.
  Reserved entries are zero. The reset, fault and mask entries point to
  distinct Thumb stubs less than 128 bytes apart.
- [Handoff from the captured loader](../../sim/stock-bootloader/application/handoff.rs)
  requires [explicit selection and a private capture](../../sim/stock-bootloader/README.md#private-capture).
  `first_instruction_masks_interrupts` checks the first instruction.
  `clears_peripherals_before_initializing_ram` follows masked register
  writes and verifies that the final NVIC pending clears follow peripheral
  reset. It checks clock enables, HSI selection, PLL configuration,
  SysTick, VTOR, flash latency and absence of flash operations.
  The trace permits either no watchdog writes or the exact startup sequence.
  Its stopping point is the first observed RAM store outside the attempt
  word and top 256 bytes of the stack. This can be a retained boot note.
- `failed_clock_switch_prevents_ram_initialization` forces the reported
  system clock source to remain PLL. The test checks the reset request
  with interrupts masked, preserved PLL configuration, untouched flash
  latency and no RAM store outside the same permitted region.
- The [application handoff scenarios](../../sim/cortexsim/tests/handoff.rs)
  verify the synthetic preset, startup with an unused interrupt pending,
  priority grouping with inherited BASEPRI and recovery from a request
  during the loader's final instructions. In the last case the test
  raises the DMA lines and line 5 after two steps, then checks PRIMASK
  and thread mode three steps later. The injected timing is a simulator
  choice. The test checks that the fan clock subsequently runs.
- The [deliberate defects](../../sim/cortexsim/defects/) `handoff-not-cleaned`
  and `early-irq-not-silenced` check that the scenarios detect a missing
  cleanup and a missing interrupt mask respectively.
