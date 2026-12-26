# Purifier simulation coverage and limits

Use [local validation](LOCAL_VALIDATION.md) for prerequisites and the
[scenario guide](../sim/cortexsim/README.md) for commands and scenarios.
[CI coverage](CI.md) explains what GitHub runs.

## Choose a test

| Question | Environment | Coverage |
| --- | --- | --- |
| Do a sensor frame, setting or MIIO request produce the expected result? | [Rust host tests](../mcu/xtask/src/main.rs) | Shared code and [product policies](PURIFIER_PROFILES.md) with synthetic inputs |
| Does the linked application start and react to peripheral events? | [CortexSim](../sim/cortexsim/README.md) | Five boards with a simulated MIIO peer and board-specific peripherals |
| Are the clocks, GPIO selections and timer encodings correct in the linked ELFs? | [Register probe](../mcu/boards/purifier-boards/PORTS.md) | All five boards, using Unicorn |
| Does a 3H image satisfy the loader's boot and handoff rules? | [Bootloader harness](../sim/stock-bootloader/README.md) | 3H slots, startup, reset, interrupted transfers and optional comparisons with a private capture |
| Does an ESP32 sender complete a transfer through a simulated restart? | [End-to-end simulation](END_TO_END_SIMULATION.md) | Companion ESP32 project with the 3H [stand-ins](../sim/standin/README.md) |

Simulation observes firmware decisions, peripheral writes and model output.
It cannot establish physical fan motion, electrical isolation, panel
brightness, sensor calibration or reliable operation on a particular
board. Timing figures below are in virtual time unless stated otherwise.

## Where does the bootloader run?

In this repository’s [CortexSim scenarios](../sim/cortexsim/tests/handoff.rs) the application starts
with a simulated handoff. The [update tests](../sim/cortexsim/tests/update.rs)
observe the flag and reset request on 3H. They cannot establish which slot a
loader would choose next. The [Unicorn boot harness](../sim/stock-bootloader/README.md)
runs a stand-in or, when supplied locally, the captured loader. Its
[receiver tests](../sim/stock-bootloader/tests/test_update_mode.py) interrupt
XMODEM reception and copying. The distinction is the input and the scenario.
CortexSim also supports a full flash image through
[`Board::from_flash_image`](https://github.com/IoT-Liberator/CortexSim/blob/dc4942ab497ac0fa2645a46102bbe2ba0b2b26cb/crates/purifier/src/board.rs).
Only runs with the capture describe the behaviour of that loader. The separate register probe needs no captured code.

## Board models

[CortexSim](https://github.com/IoT-Liberator/CortexSim) runs the linked
image on a model of the chip and wires board devices to its pins. Clock
frequencies follow from the firmware's RCC writes, pins from its GPIO
configuration, and interrupts from the EXTI and peripheral registers. A
scenario fails when the firmware reaches a register or an address that is
not modelled.

| Board | Chip and clock | Fan command | Update behaviour |
| --- | --- | --- | --- |
| 3H | F412, 56 MHz, Embassy TIM2 | TIM5 CH2 clock, modelled feedback | 3H flag and reset request |
| Elite | F412, 72 MHz, Embassy TIM5 | TIM3 CH2 | Receives the file, writes it and its mark, resets |
| 4 | GD32, 72 MHz, Embassy TIM5 | TIM2 CH2 | Loader's mark and reset |
| 4 Pro | GD32, 72 MHz, Embassy TIM5 | TIM4 CH3 | Loader's mark and reset |
| Smartmi | GD32, 120 MHz, Embassy TIM5 | TIM2 CH2 | Loader's mark and reset |

The wiring of the last four is in the [pin maps](README.md) and not measured
on a board. The Smartmi's exact chip is an assumption. The simulator's [board notes](https://github.com/IoT-Liberator/CortexSim/blob/main/docs/BOARDS.md)
list what is weak or unknown, and its [chip notes](https://github.com/IoT-Liberator/CortexSim/blob/main/docs/chips/STM32F412.md)
list the registers and their gaps. Oscillator startup and PLL lock on
silicon remain unmeasured.

### Application startup

The [3H smoke scenarios](../sim/cortexsim/tests/smoke.rs) start at the primary
slot's vector table (`0x0800C200`) and check that the application selects
its runtime table (`0x0800C400`). They also check the HSE-derived PLL setup
(16 MHz input, M = 8, N = 56, P = Q = 2, APB1 divided by two, APB2 undivided).

Every image writes its `defmt` log to a ring buffer in RAM (RTT) and never waits
for a reader. The tests read that buffer the way a debug probe does. The smoke
scenario checks the startup log and the second 500 ms heartbeat. The
[Cargo configuration](../mcu/.cargo/config.toml) defaults `DEFMT_LOG` to `info`.

The scenarios run the packed file of each board, the bytes that go onto a unit.
The ELF beside it only names symbols and log messages. The program starts at its
own [vector address](IMAGE_FORMAT.md). No bootloader runs, and no installation or
rollback.

## Motor and timing observations

### 3H fan and deadline

The [fan model](https://github.com/IoT-Liberator/CortexSim/blob/main/crates/purifier/src/devices/fan.rs) follows the output wave of TIM5 channel 2,
including the gate that TIM4 closes for the [3H deadline](SUPERVISOR_DEADLINE.md).
It records each start and stop. It turns with the inertia seen on a bench and
gives one FG pulse per clock period. A stall suppresses the feedback. The
scenarios use the motor limits and speeds of the shipping image.

The [safety scenarios](../sim/cortexsim/tests/safety/fan_interlock.rs) open PB4 with EXTI4
disabled and check that the 5 ms poll stops the clock within 50 ms.
The pending interrupt must remain unserviced. PC2 must stay unconfigured. A
stopped clock cannot tell the test when
the rotor stopped.

The other four profiles compare commanded timer registers and exercise
contact stops. Their fan models use placeholder delay and inertia. All
five have a [hardware gate](SUPERVISOR_DEADLINE.md). The deadline tests mask
interrupts and check that the fan clock stops with its timer still enabled.

### Time on buses and in flash

I²C, SPI and UART transfers take the time that the configured rates give.
The two full EEPROM reads before the first 3H motor start therefore take
about 1.9 s, and a panel frame about 10 ms. Flash erase and program take
the datasheet's typical times. None of these times was compared with a
capture from a board.

## Sensors, storage and display

| Model | What it exercises | Limit |
| --- | --- | --- |
| [PMS](https://github.com/IoT-Liberator/CortexSim/blob/main/crates/purifier/src/devices/pms.rs) | Paced frames, selectable header, checksum corruption, silence and the [Cubic identity exchange](DRIVER_PMS.md#h43-identity-and-calibration) | The serial number is synthetic. |
| [SHT3x](https://github.com/IoT-Liberator/CortexSim/blob/main/crates/purifier/src/devices/sht3x.rs) | Periodic measurements on 3H and Smartmi. The 3H scenarios exercise CRC rejection, bus errors, expiry and restart. | Synthetic values |
| [SHT4x](https://github.com/IoT-Liberator/CortexSim/blob/main/crates/purifier/src/devices/sht4x.rs), [gas sensor](https://github.com/IoT-Liberator/CortexSim/blob/main/crates/purifier/src/devices/sgp30.rs) | Climate on the other boards and Smartmi [gas compensation](DRIVER_TH.md#smartmi-gas-compensation) | The fitted parts are inferred. Synthetic values |
| [Reader](https://github.com/IoT-Liberator/CortexSim/blob/main/crates/purifier/src/devices/clrc663.rs) | [Reader](DRIVER_RFID.md) commands and a synthetic tag, off by default | Radio behaviour is not modelled. |
| [EEPROM](https://github.com/IoT-Liberator/CortexSim/blob/main/crates/purifier/src/devices/ee24.rs) | 8192-byte store, page wrap, busy time after a write and injected read errors. [Layout](EEPROM_LAYOUT.md) varies by model. | The write time is a datasheet value. |
| [3H touch](https://github.com/IoT-Liberator/CortexSim/blob/main/crates/purifier/src/devices/touch.rs), [Elite touch](https://github.com/IoT-Liberator/CortexSim/blob/main/crates/purifier/src/devices/touch_keys.rs) | Scripted responses and interrupt lines | [Gesture tests](PANEL_INPUT.md) use synthetic edges and durations. |
| [3H OLED and the other SSD1327 panels](https://github.com/IoT-Liberator/CortexSim/blob/main/crates/purifier/src/devices/ssd1327.rs) | Command state and panel memory | The pixel comparison covers the visible 128 × 96 boot and pairing frames of the 3H against [reference PNGs](../sim/golden/ui/). |
| [Smartmi OLED](https://github.com/IoT-Liberator/CortexSim/blob/main/crates/purifier/src/devices/ssd1320.rs) | Command prefix and data by DMA1 channel 5 through SPI2 | No pixel comparison |

The [3H buzzer scenarios](../sim/cortexsim/tests/buzzer.rs) follow the TIM8
output. These checks cover tone commands only. See the [UI gallery](UI_GALLERY.md)
for the rendered screens and [display driver](DRIVER_OLED.md) for controller
differences.

## Faults and reset

The [restart scenarios](../sim/cortexsim/tests/restart.rs) end the run of each model by
a fault, a panic, a hang and a missed motor deadline, up to the third time and a power cycle.
The [3H fault scenarios](../sim/cortexsim/tests/fault_stop.rs) cover failures before
and after the healthy mark, damaged records and multiple unsuccessful
starts. The exhausted-stack test enters HardFault directly, without
exercising exception stacking or a physical stack overflow.

In the 3H fault scenarios a reset request leaves the processor halted with its
peripherals at their reset values and RAM retained. The test
supplies a new [loader handoff](HANDOFF.md) without rewriting the retained
[boot-attempt record](BOOT_ATTEMPT.md). The [packed-image fault tests](../sim/stock-bootloader/tests/test_fault_reset.py)
separately observe the order of writes before reset. See [fault handling](FAULT_STOP.md).

## Update paths

The [3H update scenarios](../sim/cortexsim/tests/update.rs) answer `get_down`
with `down update_fw`, with and without a [service 91](MIIO_EXTENSIONS.md)
probe. The MCU stops the fan command, falls silent and waits for standstill
or the one-second limit. The test checks the flag in sector 2, sample bytes
outside it, the boot-attempt record and the reset request. Subsequent
transfer and boot use a separate harness. 4, 4 Pro and Smartmi write the
[mark of their loader](UPDATE_ENTRY.md#4-4-pro-and-smartmi) and reset. The Elite
[takes a file](UPDATE_ENTRY.md#elite) from the test, whole, damaged and cut off.

For the [companion update scenarios](END_TO_END_SIMULATION.md) the 3H boots
from its own flash, through the [stand-in loader](../sim/standin/README.md),
and keeps its flash over simulated restarts.

An erase that a reset or a power cut interrupts leaves the part it had
reached. What silicon leaves behind is undefined, so this is a choice for
fault injection and not a measurement.
