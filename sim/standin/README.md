# Stand-ins for the manufacturer's MCU images

**Simulation only. Never package these images, never flash them.** They have not run on a device
and are not meant to.

The manufacturer's bootloader and application of the STM32 are not in this repository and will
not be. The update of the MCU goes through that bootloader, so a simulation of the whole update
needs something in its place. This directory holds two small images, written from this
repository's own documents:

| Image | Stands in for | Written from |
|---|---|---|
| `boot-standin` (sectors 0–1, about 5 KiB) | the stock bootloader | [STOCK_BOOTLOADER.md](../../docs/rust-rewrite/STOCK_BOOTLOADER.md): flag, boot decision, hand-off, update window, receiver |
| `stock-app-standin` (primary slot) | the stock application, as far as an update needs it | the host model `MCU_APP_ENTERS` of `tests/support/stm32_update`, and section 4.1 for the flag write |

They contain no code, data or text of the manufacturer's images. Where the document gives a
length but not a wording (the `result` line), the wording is ours.

Build: `cargo build --release --locked` here (target `thumbv7em-none-eabihf`, no dependencies).
The crate is its own workspace and not a member of `mcu/`.

## How the stand-in bootloader is held to the real one

`sim/stock-bootloader/tests/test_standin.py`, three ways:

1. The bodies of the tests that pin the stock bootloader down (`test_boot_decision.py`,
   `test_update_mode.py`) run on the stand-in, unchanged: 75 cases, among them all 20 cells of
   the primary × staging matrix, the receiver's faults and the power-cut sweeps. They run on CI.
   Six bodies are excluded, each with its reason in `STOCK_ONLY` (they assert addresses inside
   the stock image, its clock setting or its debug text).
2. Tests of the stand-in's window and hand-off state against the documented figures.
3. With the private capture present (`AP3H_EVIDENCE_DIR`, see `sim/stock-bootloader/README.md`),
   17 scenarios run on both bootloaders in the emulator and everything the other processor and
   the flash can observe is compared: every byte on the link (the wording of the `result` line
   excepted), every flash operation with its address, size and value in order, the flash
   contents at the end, the outcome of each start. Without the capture these skip.

Last run with the capture: 2026-12-01, all 17 equal.

## Known differences

| Stock bootloader | Stand-in | Seen by |
|---|---|---|
| Clock from the PLL on HSE at hand-off | HSI, the reset state | nothing in the suites; our application reprograms the clock tree either way ([HANDOFF.md](../../docs/rust-rewrite/HANDOFF.md)) |
| Three status lines on USART2 | none | — |
| Sets up PWR, SYSCFG, EXTI and DMA | does not | the excluded body `test_peripherals_touched_are_the_modelled_set` |
| A pass of the window is 105 ms of tick time and a busy loop sized for 100 ms | 205 ms of tick time | `test_standin_window` |
| Each failed wait of the receiver measured 516.7 ms (16.53 s for 32) | 500 ms (16.00 s) | the side-by-side test allows for it |
| Waits by polling | sleeps (`wfi`) between ticks, so a simulator can skip the time | — |
| Accepts a staging length up to 0x74000 | also requires it to fit the 0x40000 bytes of the staging slot, since it cannot read past the end of the flash | not reachable with a CRC-valid image |
| Receiver's behaviour past 0x40000 bytes unknown (question Q4) | stops writing, keeps acknowledging | not tested |
| After a 1024-byte block: silent until a power cycle in the emulator, unpredictable on a unit | silent until a power cycle | `test_1k_blocks_silence_the_receiver` |
| Return of the application into the window (section 5.1) | same mechanism: the window's waits need the tick interrupt, which the hand-off switched off | the two `test_app_that_…` bodies |

Anything the document does not state, the stand-in cannot be trusted for. In particular it says
nothing about timing on a unit, about flash operations that are cut short, or about the real
application.

## The stand-in stock application

How the real application enters its bootloader is not known (STOCK_BOOTLOADER.md, question Q1;
[MCU_UPDATE.md](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter/blob/main/docs/MCU_UPDATE.md), "Not specified"). The stand-in does what the sender
hopes for: it polls with `get_down` every 200 ms, and when the reply's second word starts with
`update_fw` it answers with a `result` line, erases sector 2, programs the flag to 0x01, waits
200 ms and resets. It is an assumption with a name, not a finding. It has no fan, no sensors
and no properties.
