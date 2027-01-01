# Appliance simulation coverage and limits

Use [local validation](../validation/README.md) for prerequisites and the
[scenario guide](../../sim/cortexsim/README.md) for commands and scenarios.
[CI coverage](../development/ci.md) explains what GitHub runs.

## Choose a test

| Question | Environment | Coverage |
| --- | --- | --- |
| Does a sensor frame, setting or MIIO request produce the expected result? | [Rust host tests](../../mcu/xtask/src/main.rs) | Shared code and [product policies](../apps/purifier/README.md) with synthetic inputs |
| Does the linked application start and react to peripheral events? | [CortexSim](../../sim/cortexsim/README.md) | Five OLED boards with a simulated MIIO peer and board-specific peripherals |
| Can 3C and 4 Lite start, sample sensors and refuse updates? | [Arm scenarios](../../sim/cortexsim/tests/segmented.rs) | Three packed STM32F0 Cortex-M0 applications |
| What do the Smartmi fan and humidifier applications request and report? | [Smartmi CortexSim probe](../../sim/cortexsim/firmware/fan_humidifier/README.md) | CA4, ZA3, ZA4 and ZA5 protocol, inputs, fault decisions and restart behaviour |
| How do Smartmi responses compare to the originals? | [Smartmi reference comparison](../../sim/comparison/smartmi/README.md) | Shared UART oracles across six pinned reference versions on a trusted runner |
| How do readings and contact stops compare to the originals? | [Private comparison](../../sim/comparison/README.md) | Identical stimuli on eight pairs of images |
| Are the clocks, GPIO selections and timer encodings correct in the linked ELFs? | [Register probe](../../sim/cortexsim/examples/check_elf.rs) | Five OLED boards by default. Select `mb4 mb4a rmb1` for the [clock, UART pad, bus and deadline checks](../../sim/cortexsim/examples/check_elf/segments.rs) on the three polled profiles. |
| Does the original application announce its model and poll the host? | [Original firmware startup](../../sim/stock-bootloader/README.md#original-firmware-startup) | Eight profiles with private images. Only the 3H input includes its loader. |
| Does a 3H image satisfy the loader's boot and handoff rules? | [Bootloader harness](../../sim/stock-bootloader/README.md) | 3H slots, startup, reset, interrupted transfers and optional comparisons with a private capture |
| Does an ESP32 sender complete a transfer through a simulated restart? | [End-to-end simulation](paired-controllers.md) | Companion ESP32 project with the 3H [stand-ins](../../sim/standin/README.md) |

Simulation observes firmware decisions, peripheral writes and model output.
It cannot establish physical fan motion, electrical isolation, panel
brightness, sensor calibration or reliable operation on a particular
board. Timing figures below are in virtual time unless stated otherwise.

## Where does the bootloader run?

- **OLED application scenarios.** All five start at the application
  [vectors](../firmware/image-formats.md). The [3H handoff scenarios](../../sim/cortexsim/tests/handoff.rs)
  simulate inherited registers or the last instructions of a loader. The
  [update tests](../../sim/cortexsim/tests/update/slot_flag.rs) observe the flag and
  reset request. Neither set runs a manufacturer's loader.
- **Original firmware startup.** The private [`stock` target](../../sim/comparison/purifiers/main.rs)
  runs a full 3H flash image from reset. The seven other profiles start
  from their transfer payloads. The [startup matrix](../../sim/stock-bootloader/README.md#original-firmware-startup)
  lists model limitations by profile.
- **Segment display controllers.** [The two 3C revisions and 4 Lite](../../sim/cortexsim/firmware/segmented/README.md)
  run the packed applications and remap their first 48 vectors to SRAM.
  The [common comparison](../../sim/comparison/README.md) checks UART responses,
  particle measurements, motor commands and contact behaviour on eight profiles.
- **3H slot selection and recovery.** The [`bootloader` target](../../sim/stock-bootloader/README.md#public-tests)
  runs a stand-in or, when selected explicitly, the captured loader.
  [Transfer tests](../../sim/stock-bootloader/transfer.rs) exercise the receiver.
  [Interruption tests](../../sim/stock-bootloader/interruption.rs) cut power during
  reception, copying and erasure. Some [packed application tests](../../sim/stock-bootloader/application.rs)
  start directly at slot vectors to isolate the entry code.

These harnesses use the same CortexSim revision. Only a run with a captured
loader describes that loader. The separate register probe needs no
captured code.

## Smartmi fans and humidifier

The [CortexSim probe](../../sim/cortexsim/firmware/fan_humidifier/README.md) links the [fan](../apps/fan/README.md) and
[humidifier](../apps/humidifier/README.md) application libraries for the STM32F030C8
simulator model. A synthetic handoff provides vectors and retained state.
The [board profiles](../boards/smartmi.md) record the evidence for UART pins
and modeled inputs. Scenarios cover UART replies and reports, virtual panel
gestures, climate frames, fault decisions and a synthetic settings journal.
The probe does not drive the [physical indicators](../boards/smartmi.md#control-panels).
Motor motion, electrical timing and EEPROM behaviour require physical validation.

## Board models

[CortexSim](https://github.com/IoT-Liberator/CortexSim) runs the linked
image on a chip model. The [virtual assembly](../../sim/cortexsim/assembly/mod.rs)
connects devices using the [board declarations](../../mcu/boards/purifier/mod.rs).
Independent [wiring expectations](../../sim/cortexsim/wiring_reference.rs)
check routes, pin assignments and key polarity before either side of a
UART comparison. A [separate suite](../../sim/cortexsim/assembly/topology/tests.rs)
checks the mounted devices, transfer layouts and reset state. Clock
frequencies follow from the firmware's RCC writes, pins from its GPIO
configuration, and interrupts from the EXTI and peripheral registers. The [buffered startup](../../sim/cortexsim/tests/startup/resource_registers.rs)
and [cooperative startup](../../sim/cortexsim/tests/segmented/resource_registers.rs)
checks read the programmed registers against independent expectations. The Rust
application scenarios reject accesses to unmodelled registers or addresses.

| Board | Chip and clock | Fan command | Update behaviour |
| --- | --- | --- | --- |
| 3H | STM32F412RE, 56 MHz, Embassy TIM2 | TIM5 CH2 clock, modelled feedback | 3H flag and reset request |
| Elite | STM32F412RE, 72 MHz, Embassy TIM5 | TIM3 CH2 | Receives the file, writes it and its mark, resets |
| 4 | GD32, 72 MHz, Embassy TIM5 | TIM2 CH2 | Loader's mark and reset |
| 4 Pro | GD32, 72 MHz, Embassy TIM5 | TIM4 CH3 | Loader's mark and reset |
| Smartmi | GD32, 120 MHz, Embassy TIM5 | TIM2 CH2 | Loader's mark and reset |
| [3C mb4](../boards/purifier/mb4-board.md) | STM32F030C8 simulator model, 48 MHz | TIM3 CH3 | Refuses MCU updates |
| [3C mb4a](../boards/purifier/mb4a-board.md) | STM32F030C8 simulator model, 48 MHz | TIM3 CH3 | Refuses MCU updates |
| [4 Lite rmb1](../boards/purifier/rmb1-board.md) | STM32F030C8 simulator model, 48 MHz | TIM14 CH1 | Refuses MCU updates |

The [pin maps](../README.md) distinguish inferred assignments from hardware
observations. The [4 Pro](../boards/purifier/ac-m15-sc-b01.md#verification) has also run on one unit. The Smartmi's exact chip is an assumption. The simulator's [board notes](../../sim/cortexsim/docs/BOARDS.md)
list what is weak or unknown, and its [chip notes](https://github.com/IoT-Liberator/CortexSim/blob/main/docs/chips/STM32F412.md)
list the registers and their gaps. Oscillator startup and PLL lock on
silicon remain unmeasured.

### Application startup

On each OLED board the [startup test](../../sim/cortexsim/tests/startup.rs)
checks the vector table at entry and after six seconds. Only the 3H
switches tables. The others keep their entry addresses, `0x08002000` on
Smartmi and `0x08008000` on Elite, 4 and 4 Pro. The test injects an
inconsistent EEPROM read, checks the minimum number of reads for a retry
and queries `91:1` and the EEPROM fault bit of `91:3`. It expects a working
link, no EEPROM fault and zero resets. A separate case makes the EEPROM
refuse its address for 50 ms after the first failed access, then checks
that the storage fault clears. With a silent radio, the local Auto test
waits 61 s, checks that the start qualified, presses the power key and
checks the motor clock at 74 µg/m³ and after opening the contact.

For 3C and 4 Lite, the [segment display startup scenarios](../../sim/cortexsim/tests/segmented.rs)
boot the packed Cortex-M0 application, check its radio and sensors and reject
update requests. [Interruption scenarios](../../sim/cortexsim/tests/segmented/protection.rs)
cover HardFault, a hung loop and masked interrupts. [Storage tests](../../sim/cortexsim/tests/segmented/storage.rs)
use synthetic EEPROM records and exercise readback, concurrent commands and a busy bus.
[Filter accounting](../apps/purifier/filter-life.md) is checked with valid counters on both
sides of a rounding boundary. A fault after programming must prevent further
writes. [Panel tests](../../sim/cortexsim/tests/segmented/panel.rs) distinguish
the 3C mb4a lock toggle on release after 5 s from the 4 Lite unlock while
holding Mode alone for 7 s. [Identify](../protocols/service-91/README.md#4a-identify)
leaves the motor request unchanged. [Curve tests](../../sim/cortexsim/tests/segmented/curve.rs)
exercise conditional writes through the radio parser. The [combined load
test](../../sim/cortexsim/tests/segmented/air.rs) fills all three external source
slots and opens the contact during a 32-item command. It checks the motor
stop, the reply, the latch and all 48 remapped vectors. The [stack
measurement](../../sim/cortexsim/firmware/segmented/README.md#stack-use-during-a-radio-request)
applies only to the tested image and inputs.

The [OLED transfer startup cases](../../sim/cortexsim/tests/startup.rs)
model a preceding program that leaves a PLL selected, SysTick counting
and an enabled timer IRQ pending. They check these preconditions before
handing over with interrupts masked. On the 4 they exercise both the
internal oscillator and the external crystal as the inherited PLL input.
The application must mark the start healthy, accept power on and produce
a fan clock without a reset. The real loaders' register state is unknown.

On Elite, 4, 4 Pro and Smartmi, the [reset stub](../../mcu/boards/purifier-boards/src/boot/reset_entry.rs)
`__wrap_Reset` executes `cpsid i` as its first instruction. The [linker](../../mcu/apps/purifier/build.rs)
routes the reset vector and ELF entry through that stub. Only then does the runtime
select the application stack and vector table. The [interrupt tests](../../sim/cortexsim/tests/startup/interrupts.rs)
pend an enabled, unused interrupt at offsets 0 through 8 instructions.
At offset zero the simulated loader must already mask interrupts. The
application cannot prevent an interrupt taken before it executes. At later
offsets the stub must have set the mask. Startup must disable the line,
clear the pending request and leave a new request unserviced. A separate
case inherits a priority mask and priority grouping, checks the restored
grouping and starts the motor. CortexSim models the grouping register but
does not arbitrate subpriorities.

The [3H smoke scenarios](../../sim/cortexsim/tests/smoke.rs) start at the primary
slot's vector table (`0x0800C200`) and check that the application selects
its runtime table (`0x0800C400`). They also check the HSE-derived PLL setup
with an inferred 16 MHz crystal. At the [nominal 56 MHz](../../sim/cortexsim/clock_trial.rs),
M = 8, N = 56, P = 2, Q = 3 and R = 2. APB1 divides by two and APB2
runs undivided. The [clock resolver](../../mcu/crates/bus-config/src/clock.rs)
keeps the auxiliary Q output at or below 48 MHz.

The [startup task](../../mcu/apps/purifier/src/runtime/ports.rs) writes a greeting
to a `defmt` ring buffer in RAM (RTT). The 3H
[smoke scenario](../../sim/cortexsim/tests/smoke.rs) checks the greeting.
The [image harness](../../sim/cortexsim/tests/harness/image.rs)
attaches the RTT reader only to the 3H. The
[Cargo configuration](../../mcu/.cargo/config.toml) defaults `DEFMT_LOG` to `info`.

`cargo xtask sim` uses the unsigned [packed file](../firmware/image-formats.md#native-files)
for normal application startup. The OLED harness also reads the matching ELF
for symbols and log metadata. The [radio lockstep test](../../sim/cortexsim/tests/startup.rs)
and [explicit ELF cases](../../sim/cortexsim/tests/link/start_and_link.rs)
check direct ELF startup. The [deliberate defects](../../sim/cortexsim/README.md#deliberate-defects)
run directly from isolated ELFs.

## Motor and timing observations

### 3H fan and deadline

The [fan model](../../sim/cortexsim/components/fan.rs) follows the output wave of TIM5 channel 2,
including the gate that TIM4 closes for the [3H deadline](../apps/purifier/motor-deadlines.md).
It records each start and stop. The direct-feedback fixture uses the measured 3H ratio of one FG pulse per
clock period. Its start delay and rotor inertia are simulation assumptions. A stall suppresses the feedback. The
scenarios use the motor limits and speeds of the packed application.

The [safety scenarios](../../sim/cortexsim/tests/safety/fan_interlock.rs) open PB4 with EXTI4
disabled and check that the 5 ms poll stops the clock within 50 ms.
The pending interrupt must remain unserviced. PC2 must stay unconfigured. A
stopped clock cannot tell the test when
the rotor stopped.

The [other four profiles](../../sim/cortexsim/tests/safety/contact_and_stall.rs)
exercise contact stops, polling without a contact interrupt, transient
stalls and retry exhaustion. Their fan models use placeholder delay and inertia. All
five have a [hardware gate](../apps/purifier/motor-deadlines.md). The deadline tests mask
interrupts and check that the fan clock stops with its timer still enabled.

### Time on buses and in flash

I²C, SPI and UART timing depends on the configured rates and the fixture.
On 3H the two full [EEPROM reads](../drivers/storage/eeprom.md#3h)
take about 1.9 s on a clean boot. At [3.5 MHz on SPI2](../architecture/clock-tree.md#worked-example)
the 6,144-byte OLED payload alone takes 14.04 ms, before commands and
software overhead. Flash erase and program use typical datasheet times.
These figures have no matching board capture.

## Sensors, storage and display

The [H44 scenario](../../sim/cortexsim/tests/particles.rs) reads the PM2.5
property on each OLED board. Frames with a bad checksum and a value of 200
must leave the previous 60 µg/m³ unchanged. After noise and a truncated
frame, a valid 120 µg/m³ reading must reach the host without a reset.
The [segment cases](../../sim/cortexsim/tests/segmented/particles.rs) keep
PM10 at 80 for both H44 layouts and check the separate unitless index
at 8 or 39. A corrupt frame cannot renew the previous reading.

For the [Cubic scenarios](../../sim/cortexsim/tests/particles/dialogue.rs)
the test harness replaces the default sensor with a scripted UART peer.
It observes requests, injects separate replies and measurements, and varies
the effect of Wake and GPIO recovery. The [OLED diagnostic scenarios](../../sim/cortexsim/tests/particles/diagnostics.rs)
exercise the radio-facing firmware. A [separate SRAM-only probe](../../sim/cortexsim/firmware/particle-diagnostics/README.md)
supplies an explicit synthetic local grant to the same monitor. The current
radio cannot supply this grant. See [the transport limits](../protocols/service-91/particle-diagnostics.md).

| Model | What it exercises | Limit |
| --- | --- | --- |
| [PMS and scripted UART peer](../../sim/cortexsim/tests/harness/particle_uart.rs) | Paced frames, selectable header, checksum corruption and silence. The scripted peer handles the [Cubic identity exchange](../drivers/sensors/particles.md#h43-identity-and-calibration) | The serial number is synthetic. |
| [SHT3x](../../sim/cortexsim/components/mod.rs) | Periodic measurements on 3H and Smartmi. [Both boards](../drivers/sensors/climate.md#verification) exercise CRC rejection, silence, expiry and restart. | Synthetic values |
| [SHT4x](../../sim/cortexsim/components/mod.rs), [gas sensor](../../sim/cortexsim/components/mod.rs) | [CRC rejection and recovery](../../sim/cortexsim/tests/sensor_bus/climate.rs) on Elite, 4 and 4 Pro, and Smartmi [gas compensation and restart](../drivers/sensors/climate.md#smartmi-gas-compensation) | The fitted parts are inferred. Synthetic values |
| [Reader](../../sim/cortexsim/components/mod.rs) | [Reader](../drivers/storage/rfid.md) commands with a [synthetic tag](../../sim/cortexsim/assembly/stimuli.rs). The default fixture attaches a reader where fitted and leaves its field empty. | The RF link is not modelled. |
| [EEPROM](../../sim/cortexsim/assembly/i2c.rs) | The assembly applies the [declared capacity and page size](../../mcu/crates/drivers/timing.rs) when known. The 3H uses 8,192 bytes and 32-byte pages. [Segment storage tests](../../sim/cortexsim/tests/segmented/storage.rs) exercise 8-, 16- and 32-byte pages on 4 Lite. | Fallback geometry and write timing are simulation assumptions. The [layout](../apps/purifier/eeprom-layout.md) describes only mapped data. |
| [3H touch](../../sim/cortexsim/components/touch.rs), [Elite touch](../../sim/cortexsim/components/touch_keys.rs) | Scripted responses and interrupt lines | [Gesture tests](../apps/purifier/controls.md) use synthetic edges and durations. |
| [3H OLED and the other SSD1327 panels](../../sim/cortexsim/components/mod.rs) | Command state and panel memory | Checks selected [reference frames](../../sim/golden/ui/) in display RAM. |
| [Smartmi OLED](../../sim/cortexsim/components/mod.rs) | Command prefix and data by DMA1 channel 5 through SPI2 | Checks the [model images](../../sim/cortexsim/tests/display/panel_and_lights.rs) and pairing page in display RAM. |

The [display suite](../../sim/cortexsim/tests/display.rs) compares the full
128 × 96 pairing image with a reference on all five boards. It checks the
QR region after cancellation and expiry. The [window test](../../sim/cortexsim/tests/display/oled_frames.rs)
compares the timer and Matter mark separately on the main screen. These
are pixel comparisons in simulated panel memory. The [touch scenarios](../../sim/cortexsim/tests/display/touch.rs)
on 3H and Elite check that a touch interrupt leaves pending fan and contact
edges intact. On Elite they also exercise a missed release interrupt and
a bus outage while a pad is held.

The [buzzer scenarios](../../sim/cortexsim/tests/buzzer.rs) observe TIM8
on 3H, 4, 4 Pro and Smartmi, and TIM14 with the chime strike on Elite.
They distinguish [the update request from the resulting waveform](../drivers/inputs/buzzer.md#physical-outputs).
A fault with an invalid boot record leaves the unit halted so a reset
cannot hide a running buzzer. See the [UI gallery](../gallery/walkthrough/README.md)
for the rendered screens and [display driver](../drivers/displays/oled.md) for controller
differences.

## Faults and reset

The [restart scenarios](../../sim/cortexsim/tests/restart.rs) end the run of each OLED model by
a fault, a panic, a hang and a missed motor deadline, up to the third time and a power cycle.
The [fault scenarios](../../sim/cortexsim/tests/fault_stop.rs) pend an
unhandled interrupt before and after the healthy mark. The 3H cases use
SPI5 and check the retained record. The transfer cases use the window
watchdog line and inspect the backup registers and `91:7`. The
[3H slot cases](../../sim/cortexsim/tests/fault_stop/slot.rs) also cover
damaged records and multiple unsuccessful starts. The exhausted-stack test enters HardFault directly, without
exercising exception stacking or a physical stack overflow.

In the 3H fault scenarios a reset request leaves the processor halted with its
peripherals at their reset values and RAM retained. The test
supplies a new [loader handoff](../firmware/handoff.md) without rewriting the retained
[boot-attempt record](../firmware/boot-attempt.md). The [packed-image fault tests](../../sim/stock-bootloader/application/faults.rs)
separately observe the order of writes before reset. See [fault handling](../apps/purifier/fault-stop.md).

## Update paths

The [3H update scenarios](../../sim/cortexsim/tests/update/slot_flag.rs) answer `get_down`
with `down update_fw`, with and without a [service 91](../protocols/service-91/README.md)
probe. The MCU stops the fan command, falls silent and waits for standstill
or the one-second limit. The test checks the flag in sector 2, sample bytes
outside it, the boot-attempt record and the reset request. Subsequent
transfer and boot use a separate harness. 4, 4 Pro and Smartmi write the
[mark of their loader](../firmware/update-entry.md#4-4-pro-and-smartmi) and reset. The Elite
[takes a file](../firmware/update-entry.md#elite) from the test, whole, damaged and cut off.

For the [companion update scenarios](paired-controllers.md) the 3H boots
from its own flash, through the [stand-in loader](../../sim/standin/README.md),
and keeps its flash over simulated restarts.

An erase that a reset or a power cut interrupts leaves the part it had
reached. What silicon leaves behind is undefined, so this is a choice for
fault injection and not a measurement.
