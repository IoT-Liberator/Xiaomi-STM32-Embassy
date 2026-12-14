# Purifier simulation coverage and limits

Use [local validation](LOCAL_VALIDATION.md) for prerequisites and the
[Renode guide](../sim/renode/README.md) for commands, suites and reports.
[CI coverage](CI.md) explains when GitHub runs the 3H suites and how to
run the other four boards locally.

## Choose a test

| Question | Environment | Coverage |
| --- | --- | --- |
| Do a sensor frame, setting or MIIO request produce the expected result? | [Rust host tests](../mcu/xtask/src/main.rs) | Shared code and [product policies](PURIFIER_PROFILES.md) with synthetic inputs |
| Does the linked application start and react to peripheral events? | [Renode](../sim/renode/README.md) | Five boards with a simulated MIIO peer and board-specific peripherals |
| Are the clocks, GPIO selections and timer encodings correct in the linked simulator ELFs? | [Register probe](../mcu/boards/purifier-ports/PORTS.md) | Elite, 4, 4 Pro and Smartmi, using Unicorn |
| Does a 3H image satisfy the loader's boot and handoff rules? | [Bootloader harness](../sim/stock-bootloader/README.md) | 3H slots, startup, reset, interrupted transfers and optional comparisons with a private capture |
| Does an ESP32 sender complete a transfer through a simulated restart? | [End-to-end simulation](END_TO_END_SIMULATION.md) | Companion ESP32 project with the 3H [stand-ins](../sim/standin/README.md) |

Simulation observes firmware decisions, peripheral writes and model output.
It cannot establish physical fan motion, electrical isolation, panel
brightness, sensor calibration or reliable operation on a particular
board. Timing figures below are in virtual time unless stated otherwise.

## Board models

Renode 1.16.1 uses explicit timer frequencies in the platform descriptions.
RCC writes alone do not set those frequencies. GPIO and EXTI inputs are
wired separately where the test needs a level and an interrupt. This lets
a scenario check both paths while leaving physical pin routing and port
selection to separate checks.

| Platform | Clock model | Fan command | Update behaviour |
| --- | --- | --- | --- |
| [3H](../sim/renode/platforms/ac-m6-b01.repl) | F412, 56 MHz, Embassy TIM2 | TIM5 CH2 clock, modelled feedback | 3H flag and reset request |
| [Elite](../sim/renode/platforms/meb1.repl) | F412, 72 MHz, Embassy TIM5 | TIM3 CH2 | Stop and hold |
| [4](../sim/renode/platforms/mb5.repl) | GD32, 72 MHz, Embassy TIM5 | TIM2 CH2 | Stop and hold |
| [4 Pro](../sim/renode/platforms/vb4.repl) | GD32, 72 MHz, Embassy TIM5 | TIM4 CH3 | Stop and hold |
| [Smartmi](../sim/renode/platforms/za1.repl) | GD32, 120 MHz, Embassy TIM5 | TIM2 CH2 | Stop and hold |

The [GD32 model](../sim/renode/platforms/gd32-purifier.repl) combines a
Cortex-M4F with an F1-style peripheral map and
[register responses](../sim/renode/models/ProductDevices.cs) for the clock
and power controllers. It models oscillator status flags and clock
switch acknowledgements. Oscillator startup, PLL lock and bus timing on silicon
remain unmeasured. Elite routes the PA5 contact to EXTI5 independently of
the PB5 PWM output.

### Application startup

The [3H smoke suite](../sim/renode/tests/smoke.robot) starts at the primary
slot's vector table (`0x0800C200`) and checks that the application selects
its runtime table (`0x0800C400`). It also checks the HSE-derived PLL setup
(16 MHz input, M = 8, N = 56, P = Q = 2, APB1 divided by two, APB2 undivided).
TIM2, TIM4, TIM5 and TIM8 each use 56 MHz in this model.

The [3H simulation logger](../mcu/boards/board-3h/src/sim_log.rs) routes raw `defmt` frames over USART2 to a file
backend for `defmt-print`. The smoke test checks the startup log and second
500 ms heartbeat. The [Cargo configuration](../mcu/.cargo/config.toml)
defaults `DEFMT_LOG` to `info`. The logger requires no simulated pin mux.
USART2 has other assignments on the simulator profiles.

The [product suite](../sim/renode/tests/products.robot) runs Elite, 4,
4 Pro and Smartmi as separate ELFs. It also starts each verified binary
payload directly at its own [vector address](IMAGE_FORMAT.md). This checks
the extracted image without ELF loader metadata. It exercises no bootloader,
installation or rollback on those four boards.

## Motor and timing observations

### 3H fan and deadline

[FanModel](../sim/renode/models/FanModel.cs) watches 16-bit and 32-bit
writes to TIM5 CR1, CCER, PSC and ARR. A run requires CEN, CC2E and an open
timer gate. The model records each start and stop in microseconds, even for
a run shorter than its 1 ms feedback tick. Its 100 ms spin-up and one FG
pulse per ten clock periods are synthetic defaults. `Stalled` suppresses
feedback and `PulseFG` injects an edge.

Renode lacks the timer slave mode used by the [3H deadline](SUPERVISOR_DEADLINE.md).
The fan model applies gating from the TIM5 SMCR write and TIM4 trigger
state, tracking the one-pulse deadline. The release's SMCR readback is
zero. Every millisecond the model compares its other tracked registers
with Renode. A nonzero `ShadowMismatches` indicates model disagreement.
`ShadowMismatchMask` identifies TIM4 counting state (1), TIM5 CR1 (4),
CCER (8), PSC (16) or ARR (32). Byte writes, output waveform shape and
full preload behaviour are outside the model.

The [safety suite](../sim/renode/tests/safety.robot) opens PB4 with EXTI4
disabled and checks that the 5 ms poll stops the clock within 50 ms.
The pending interrupt must remain unserviced. The optional brake variant
checks PC2 ordering against TIM5 using `BrakeOrderViolations`. A stopped
clock cannot tell the test when the rotor stopped.

The other four profiles compare commanded timer registers and exercise
contact stops. They have no continuous fan model. Among these four, only
4 Pro uses an independent TIM3 deadline interrupt. The 3H timer-gate
results apply only to 3H.

### Timer comparisons in Renode 1.16.1

A thread-mode alarm near a half-period boundary can arrive one 16-bit
counter wrap late, about 65.5 ms at 1 MHz. The 3H supervisor uses a dedicated
TIM4 compare interrupt, independent of the Embassy alarm queue.

The pinned timer model also misses a compare value of zero. If no earlier
alarm is scheduled, thread-mode timers can stall while UART interrupts
still wake the link. [CompareZeroFix](../sim/renode/models/CompareZeroFix.cs)
checks channel 2 of the relevant time-driver timer once per millisecond.
When the compare interrupt is enabled and the low 16 bits are zero, it
writes 1 and increments `Repairs`. The [3H button test](../sim/renode/tests/button.robot)
disables this repair to demonstrate the stall, then re-enables it and
checks recovery. The repair changes only the simulator.

## Sensors, storage and display

| Model | What it exercises | Limit |
| --- | --- | --- |
| [PMS](../sim/renode/models/PmsModel.cs) | Paced 3H USART6 frames, selectable header, checksum corruption and silence | No [Cubic identity exchange](DRIVER_PMS.md#h43-identity-and-calibration). Other boards receive synthetic H44 frames from the serial peer. |
| [SHT3x](../sim/renode/models/Sht3xModel.cs) | Periodic measurements on 3H and Smartmi. The 3H suite exercises CRC rejection, expiry and restart. | Invalid data models a silent sensor. Host tests exercise bus errors. |
| [Product devices](../sim/renode/models/ProductDevices.cs) | SHT4x, Elite touch and Smartmi [gas compensation](DRIVER_TH.md#smartmi-gas-compensation) | Synthetic values. The [reader](DRIVER_RFID.md) stub cannot select a tag. |
| [EEPROM](../sim/renode/models/Ee24Model.cs) | 8192-byte backing store, injected read errors and counts of bytes written. [Layout](EEPROM_LAYOUT.md) varies by model. | No NACK or programming delay. The model cannot infer how many bytes the master consumed and leaves its read pointer unchanged. |
| [3H touch](../sim/renode/models/TouchModel.cs) | Scripted I2C3 responses and PC7 interrupt | [Gesture tests](PANEL_INPUT.md) use synthetic edges and durations. |
| [3H OLED](../sim/renode/models/Ssd1327Model.cs) | SSD1327 command state and 128 × 128 four-bit RAM on SPI2, D/C on PB14 | [Pixel comparison](../sim/renode/tests/OledFrame.py) covers the visible 128 × 96 boot and pairing frames against [reference PNGs](../sim/renode/golden/ui/). |
| [Other OLEDs](../sim/renode/models/ProductDevices.cs) | Command prefix and data byte counts. Smartmi checks [DMA1 channel 5](../sim/renode/models/ProductDma.cs) through SPI2. | No full panel RAM comparison. DMA duration uses SPI bit periods without bus arbitration. |

The [3H buzzer test](../sim/renode/tests/buzzer.robot) reads TIM8 CR1, CCER,
ARR and CCR3. The timer model does not retain BDTR. These checks cover
tone commands only. See the [UI gallery](UI_GALLERY.md) for the rendered
screens and [display driver](DRIVER_OLED.md) for controller differences.

## Faults and reset

The [3H fault suite](../sim/renode/tests/fault.robot) covers failures before
and after the healthy mark, damaged records and multiple unsuccessful
starts. Renode delivers an undefined instruction as UsageFault. Its
exhausted-stack test enters HardFault directly, without modelling exception
stacking or a physical stack overflow.

On the ordinary 3H platform a reset request leaves the processor halted
with VTOR zero, retains RAM and clears timer and fan counters. The test
supplies a new [loader handoff](HANDOFF.md) without rewriting the retained
[boot-attempt record](BOOT_ATTEMPT.md). The [packed-image fault tests](../sim/stock-bootloader/tests/test_fault_reset.py)
separately observe the order of writes before reset. See [fault handling](FAULT_STOP.md).

## Update paths

The [3H update suite](../sim/renode/tests/update.robot) answers `get_down`
with `down update_fw`, with and without a [service 91](MIIO_EXTENSIONS.md)
probe. The MCU stops the fan command, falls silent and waits for standstill
or the one-second limit. The test checks the flag in sector 2, sample bytes
outside it, the boot-attempt record and the reset request. Subsequent
transfer and boot use a separate harness. The [other four profiles](UPDATE_ENTRY.md)
remain silent and stopped until reset, without writing the 3H flag.

The [paired 3H platform](../sim/renode/platforms/ac-m6-b01-e2e.repl) adds
three facilities for the [companion update scenarios](END_TO_END_SIMULATION.md).

- A 32 KiB boot alias at address zero supplies the initial stack and reset
  vector after a simulated restart.
- [FlashEraseFix](../sim/renode/models/FlashEraseFix.cs) completes erases
  of sectors 4 and 5. The release model otherwise clears only the first
  16 KiB of sector 4 and 64 KiB of sector 5, leaving stale bytes after
  replacing a longer image with a shorter one.
- [WriteTrap](../sim/renode/models/WriteTrap.cs) pauses the simulated copy
  on a selected byte write. The suite arms it after reset because the
  watchpoint does not survive reset.

Flash operations are instantaneous in these models. An interruption between
two operations cannot reproduce a partially programmed cell or a power loss
during a physical erase.
