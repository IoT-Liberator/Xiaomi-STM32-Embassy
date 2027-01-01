# Firmware scenarios on CortexSim

The [Smartmi fan and humidifier](firmware/fan_humidifier/README.md) use a separate simulation target.
The [function guide](../../docs/validation/functions.md) links the tests by appliance.

All eight packed purifier applications run on [CortexSim](https://github.com/IoT-Liberator/CortexSim),
which models the cores and peripherals. The [assemblies](assembly/topology/declarations.rs)
connect those components using the same board declarations as firmware. The scenarios are Rust
tests in virtual time, with synthetic peripherals and a MIIO peer. The
[simulation guide](../../docs/simulation/README.md) explains what they can
establish, and [CI coverage](../../docs/development/ci.md) what runs automatically.

[Segment panel tests](tests/segmented.rs) exercise both 3C revisions and 4 Lite.
The [panel guide](firmware/segmented/README.md) covers the different key
layouts, service 91, memory measurements and limits of these simulations.
Start with [the radio](tests/segmented/radio.rs), [feedback](tests/segmented/motor.rs),
[power and lock](tests/segmented/panel.rs) or [persistent records](tests/segmented/storage.rs).
[AutoCurve](tests/segmented/curve.rs) checks conditional control and
[cooperative Auto](tests/segmented/air.rs) checks source arbitration and memory use. The
[fan and humidifier suite](tests/fan_humidifier/main.rs) exercises the other
appliance families. Their simulation firmware shares [clock and GPIO setup](../../mcu/boards/stm32f0-wiring/peripherals/mod.rs)
and a [polled UART](../../mcu/boards/stm32f0-wiring/peripherals/uart.rs). The reset vectors and pin
assignments remain specific to each design.

The [original firmware tests](../stock-bootloader/README.md) use the same
manifest. They cover startup on each board and a separate 3H loader suite.
`cargo xtask sim` selects only Rust application scenarios.

## Where a simulated connection belongs

The [manifest](Cargo.toml) pins the core, device models and host protocol to
one CortexSim revision. The core enables the three families used by these
assemblies, STM32F0, STM32F4 and GD32F30x.
[Assembly](assembly/mod.rs) selects the chip and wiring. Use the simulator's
`Board` interface to attach components and exchange UART bytes. A [touch controller](components/touch_keys.rs) receives
a narrower `soc::Context` for operations such as driving its interrupt pin.

Keep one reader per event queue. A board-wide drain consumes events on every
port. A [reference observer](../comparison/smartmi/reference.rs) that needs
one USART or an undrained trace inspects that port directly. A successful
`rx_byte` dispatch confirms a mapped peripheral. The [link noise
scenarios](tests/link/host_commands.rs) check separately that the USART
starts each burst and empties its input queue before the next one.
UART queues live under `st`. Virtual time and pin and waveform events live
under `soc`. Chip-specific observations such as F0 timer bus activity
belong to the corresponding family.

## Run

From `mcu/`, with the [firmware toolchain](../../docs/validation/README.md):

```sh
cargo xtask sim --board mb3           # 3H
cargo xtask sim --board meb1          # or mb5, vb4, za1
cargo xtask sim --board mb4           # or mb4a, rmb1
cargo xtask sim --board vb4 door      # only the scenarios with this word in their name
cargo xtask sim --board mb3 --suite restart  # only this test file
cargo xtask sim-defects               # OLED, or --only NAME, --shard 1/8
cargo xtask sim-defects --segmented   # segment panels, or --only NAME, --shard 1/4
```

`cargo xtask sim` packs the selected image, prints its SHA-256 and runs the scenarios on
the unsigned [packer output](../../docs/firmware/image-formats.md#native-files). The [OLED harness](tests/harness/image.rs)
uses the matching ELF for symbols and log messages. The [radio lockstep test](tests/startup.rs)
and [explicit ELF cases](tests/link/start_and_link.rs) also exercise direct ELF startup.
The [segment harness](tests/segmented.rs)
checks the transfer and boots its payload. Options of the test program go after
`--`, for example `-- --nocapture`. A scenario also fails when the firmware uses a register or an address that
the simulator does not model.

## Run one virtual appliance

From this directory, choose a product explicitly. The same runner accepts a
linked ELF or the native image produced by the [firmware build](../../docs/validation/README.md).
An EEPROM image, if supplied, belongs to this run only. The runner queues
the complete [host reply](hosts/miio.rs) supplied to `--ask` at the given
virtual millisecond. Include `down` for a command sent on the next poll.

```sh
cargo run --release --locked --bin ambassador-run -- \
    --board mb3 ../../mcu/target/pack/mb3.bin --ms 5000 --ask 1500 'down get_properties 91 1'
```

[Board wiring and limits](docs/BOARDS.md) covers the eight firmware targets
and a ninth assembly, `mb5a`, for which there is no installation profile.
[Inputs](docs/INPUTS.md) lists the optional probes. [Timing](docs/SCENARIO_TIMING.md)
explains virtual time, clock changes and what the tests measure.
[Run the board server](../../docs/simulation/paired-controllers.md#start-the-board-server)
or [start the paired radio scenarios](../../docs/simulation/paired-controllers.md#run-the-paired-tests)
with a companion checkout. The [local Rust update suite](tests/cosim_update/README.md)
uses the companion sender to test interrupted transfers through the synthetic loader.

## Where to start

The [suite list](../../mcu/xtask/src/sim.rs) selects by the fixture's
requirements. The exact product selector and ELF still travel to every
test. A case that names an assembly uses that assembly's pin, register
or sensor expectations. Assembly selection never substitutes the product
identity on the wire. The segment suite uses its own assembly fixtures.

| Fixture requirement | Cases that rely on it | Comparable coverage elsewhere |
| --- | --- | --- |
| Called native slot | [Initial vectors, clocks, pins and RTT greeting](tests/smoke.rs), [attempt counting and return to the loader](tests/boot_attempt.rs), [stock call state and interrupt masking through handoff](tests/handoff.rs) | [Startup](tests/startup.rs), [reset-entry transfer boot](tests/transfer_boot.rs) and [segment protection](tests/segmented/protection.rs) exercise their own entry contracts. |
| Touch surface with a rear key | [Tap, hold and chord gestures](tests/gestures.rs), [IRQ, bounce, key counts and slow UART](tests/key_sampling.rs) | [Display](tests/display.rs), [link](tests/link.rs) and [segment panel](tests/segmented/panel.rs) exercise other input roles. The RTT traces and physical key combinations belong to the touch-and-rear fixture. |
| Full EEPROM records | [Two complete reads, missed and corrupted reads, restore races, filter mirror, foreign marker and V17 values](tests/settings_memory.rs) | [Restart](tests/restart.rs) verifies failed-read isolation and recovery from a known saved ON state on each OLED. [Segment storage](tests/segmented/storage.rs) covers the sparse records. |
| Climate device and wire map | [SHT3x commands, calibrated values and V17 outage counter](tests/climate.rs) | [Sensor bus](tests/sensor_bus.rs) verifies silent or corrupt samples, expiry and recovery across the OLEDs. Periodic restart applies to both fitted SHT3x assemblies. [Segment climate](tests/segmented/climate.rs) uses its own device fixture. |
| Factory contact events and hardware motor deadline | [Opening events, retries and fault mask](tests/events.rs) and [immediate motor stop, sustained cancellation, interrupt priorities and the 20 ms hardware gate](tests/main_loop_timing.rs) across OLEDs | [Safety](tests/safety.rs) and [segment motor](tests/segmented/motor.rs) check their respective contact, stall and restart contracts. |

Start with [link.rs](tests/link.rs) for the first MIIO exchange,
[safety.rs](tests/safety.rs) for motor interlocks and
[curve.rs](tests/curve.rs) for Auto speed tables. A plain OLED test runs on
every OLED in scope. The `scenarios!` lists register additional cases for
assemblies with the required physical fixture. The generated name carries
the assembly selector, for example `mb5::auto_uses_fresh_samples_then_the_minute_mean`.

The [independent profile](tests/harness/profile.rs) supplies the expected
MIIO identity, property IDs, buses and motor response. Its fixture mapping
is separate from the resolver used to build the product. A new combination
needs independent expectations for its identity and every affected
fixture. The runner checks that every selected case actually ran.

The [runner](tests/harness/sim.rs) advances virtual time and checks register
accesses on the OLED profiles. [Unit](tests/harness/unit.rs) exposes the common
operations. [Image setup](tests/harness/image.rs) passes both slot and transfer
files to [ProductBoard](assembly/mod.rs). Each loader checks its own native
format before the simulator executes the bytes. A deliberate fault build
runs from its ELF instead. The [wiring checks](wiring_reference.rs)
keep the expected pins and UARTs independent of the product declarations.
The [ELF register probe](examples/check_elf.rs) checks UART pad selection after
firmware initialization alongside the clock and interrupt witnesses. The pinned
UART model sends bytes by controller instance. Configured GPIO mux and fixed-pad
AFIO routes are therefore verified through registers. The simulator-only mb5a
has no qualified particle UART pads or register probe.
The [peripheral probes](tests/harness/peripherals.rs) expose hardware-specific
operations and the [RTT reader](tests/harness/log.rs) collects firmware logs
when available. A [shared peer](tests/harness/miio.rs) drives the host link.

The [scenario inventory](docs/migration/README.md) maps each test on the
reference pin to its present owner, input and independent observation.
It distinguishes missing firmware and historical expectations from current passes.

## Scenarios by subject

| Topic | What the scenarios observe |
| --- | --- |
| [Function coverage](tests/functions/main.rs) | Each row of the [OLED function table](tests/functions/model_expectations.md), including absence checks and a documented reason for each gap |
| [Segment panels](tests/segmented.rs) | [Local controls](firmware/segmented/README.md#local-controls), [service 91](firmware/segmented/README.md#service-91), sensors, settings, motor timing, [watchdog and restart latch](tests/segmented/protection.rs) and [update refusal](tests/segmented/operation.rs) |
| [Startup on OLED boards](tests/startup.rs) | Vector tables, recovery from late or mismatched EEPROM reads and boot qualification after a minute with no radio replies. The four OLED transfer profiles also inherit a running PLL, SysTick and a pending timer interrupt. |
| [OLED transfer handoff](tests/startup/interrupts.rs) | Interrupts pending at entry or during the first eight instructions, inherited priority masks and grouping. The simulated loader must cover the interval before the first instruction. |
| [3H startup](tests/smoke.rs), [handoff](tests/handoff.rs), [boot attempts](tests/boot_attempt.rs) | Slot vectors, clocks, pins, log output, inherited state, healthy mark and recovery |
| [MIIO](tests/link.rs), [events](tests/events.rs) | Model announcement, host loss and extension renegotiation, [service 91](../../docs/protocols/service-91/README.md), [full-length requests and replies with a delayed consumer](tests/link/radio_buffers.rs), door events and stall mask |
| [Auto and Favorite](tests/curve.rs) | PM2.5 samples, settling time and measured clock in [one comparator](tests/curve/speeds.rs), [custom curves](../../docs/apps/purifier/auto-curve.md), restored speeds |
| [Motor safety](tests/safety.rs), [fault stop](tests/fault_stop.rs) | Watchdog, stalled motor task, unexpected IRQ before and after the healthy mark, contact stops, retries, latch and air treatment power |
| [Timing](tests/main_loop_timing.rs), [supervisor deadline](tests/supervisor_deadline.rs) | [Control and motor gaps under load](tests/control_timing.rs), lost timer interrupts, hardware gating with interrupts masked and TIM4 to TIM5 trigger timing on 3H |
| [Restart](tests/restart.rs) | Fault, panic, hang and missed deadline, recovery of the saved mode, third-stop lockout and reason in `91:7` |
| [Particles](tests/particles.rs), [climate](tests/climate.rs), [bus](tests/sensor_bus.rs) | H44 checksum rejection and resynchronisation on all five boards, freshness, power lines, sensor identity and bus recovery |
| [Cooperative Auto](tests/particles/external_air.rs) | Separate PM2.5 and PM10 UART reports, both expiry orders, PM1 telemetry, TVOC demand and gas filter selection on all five OLED profiles |
| [Gas sensing](tests/sensor_bus/gas.rs) | Raw index and native ppb, warm-up, conversion cadence, CRC failure and restoration. Smartmi and a synthetic optional sensor on Elite use the same I²C protocol. The simulation does not establish which part is fitted. |
| [Particle exchange](tests/particles/dialogue.rs) and [diagnostic access](tests/particles/diagnostics.rs) | Shared UART peer, H43 response timing, calibration and fallback on eight profiles, service 91 capture and TX refusal on five OLED profiles |
| [Active diagnostics](firmware/particle-diagnostics/README.md) | Explicit temporary authorization in an isolated SRAM probe with simulated time and UART inputs |
| [Settings](tests/settings_memory.rs), [saved power](tests/link/start_and_link.rs), [filter](tests/filter.rs) | Two-pass reads, foreign images, EEPROM retention, [filter](../../docs/apps/purifier/filter-life.md) use and tag changes on all five boards |
| [Panel](tests/display.rs), [keys](tests/key_sampling.rs), [gestures](tests/gestures.rs), [buzzer](tests/buzzer.rs) | [Pixel comparisons](../golden/ui/), brightness, panel startup, [touch interrupts](tests/display/touch.rs), local fault recovery, lock, buzzer at fault and update entry, network reset |
| [Filter retention](tests/update/filter.rs) | [77% fixtures](../../docs/apps/purifier/filter-life.md#checking-a-filter-across-an-mcu-update) across OLED update handover, Elite file reception and [segment update refusal followed by reset](tests/segmented/storage.rs) |
| [Loader flag](tests/update/slot_flag.rs), [flash mark](tests/update/page_mark.rs), [update handoff](tests/update/handover.rs) | Stop before update, marker or flag, reset and recovery when the handoff stalls |
| [Elite file receiver](tests/update/receiver.rs) | Whole, damaged, interrupted and repeated transfers, with the marker only after a complete valid image |
| [Transfer boot](tests/transfer_boot.rs) | Watchdog, inherited RAM, failed-start records and loader handover on transfer boards, plus the 4 Pro Wi-Fi supply |

Faults enter from outside the firmware. The [slot handoff](tests/harness/handoff.rs)
uses a synthetic jump and known register state. These application scenarios run
without the manufacturer bootloader. The [board register probe](../../mcu/boards/purifier-boards/PORTS.md)
covers additional pin, timer, feedback and interrupt behaviour. The [update with
the ESP32](../../docs/simulation/paired-controllers.md) runs in the companion repository.

## Deliberate defects

Each file in [`defects/`](defects/) or its [panel subdirectory](defects/segmented/)
introduces one regression. A `Board:` line lists the affected profiles. `Suite:` identifies
the test file. Each `Fails:` line identifies a scenario and a distinctive part of its
assertion message. In either field `{board}` expands to the profile ID. A common
defect can name [different suites](defects/cubic-wrong-wake.patch) for OLED and segment
panels in separate blocks. It runs once per profile, independently of how many
scenarios witness the failure.

The [runner](../../mcu/xtask/src/defects.rs) uses Git and GNU `patch` to copy tracked
MCU sources into isolated directories below `target/`. Each shard builds an unmodified
ELF per selected profile and checks the named scenarios before applying any patch.
It then rebuilds with one defect at a time. Every named assertion must fail for the
specified reason. A stale patch, a compile error or a different failure fails the job.
The copy is marked and `pack` refuses it. Regular profile jobs run the complete
scenarios against packed files.

`--only` accepts comma-separated names and cannot be combined with `--shard`.
