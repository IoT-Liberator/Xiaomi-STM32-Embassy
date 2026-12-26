# Firmware scenarios on CortexSim

The purifier application runs here for all five boards on [CortexSim](https://github.com/IoT-Liberator/CortexSim),
a Cortex-M simulator with models of the boards. The scenarios are Rust
tests in virtual time, with synthetic peripherals and a MIIO peer. The
[simulation guide](../../docs/SIMULATION.md) explains what they can
establish, and [CI coverage](../../docs/CI.md) what runs automatically.

## Run

From `mcu/`, with the [firmware toolchain](../../docs/LOCAL_VALIDATION.md):

```sh
cargo xtask sim                       # 3H
cargo xtask sim --board meb1          # or mb5, vb4, za1
cargo xtask sim --board vb4 door      # only the scenarios with this word in their name
cargo xtask sim --suite restart       # only this test file
cargo xtask sim-defects               # or --only NAME, --shard 1/8
```

`xtask` packs the image of the board, prints its SHA-256 and runs the scenarios on
that file, the bytes that go onto a unit. The ELF beside it gives the names of
symbols and log messages ([`image.rs`](tests/harness/image.rs)). Options of the test program go after
`--`, for example `-- --nocapture`. A scenario also fails when the firmware uses a register or an address that
the simulator does not model.

Only the scenarios of the board are started, and the run fails if not every one of
them ran. [`sim.rs`](../../mcu/xtask/src/sim.rs) has the test files of each board. A
scenario in a module with the name of a board, such as `mb5::…`, is for that board. A new
test file goes into that list. The boards themselves, and what can be done to them, are in
[`tests/harness/`](tests/harness/mod.rs).

A name is a sentence that begins with its subject; only in the module of a board (`mb5::…`) is
the board the subject, and the name begins with the verb.

Unusual states are made from outside: a silent sensor, a noisy EEPROM, a panic, a
hang, a lost interrupt. The firmware has no code for the tests.

The simulator's revision is fixed in [`Cargo.toml`](Cargo.toml) and
`Cargo.lock`. Its models and their own tests live in its repository.

## All models

[`tests/functions/`](tests/functions/main.rs) reads the [table of functions](../../docs/FUNCTIONS.md)
and tries every row. What the table promises must work, and what it leaves out
must be missing for the reason given there. A new function goes into the table
and into this test.

[`tests/restart.rs`](tests/restart.rs) ends a run by a fault, a panic, a hang and a missed
motor deadline. The unit starts again in its mode, the third time it stays stopped until a
power cycle, and `91:7` tells how the run ended.

The 4, 4 Pro and Smartmi hand over to their loader at an update offer, after three failed
starts and without a host ([`boards_with_loader_mark.rs`](tests/boards_with_loader_mark.rs)).
A hang on the way there does not count as a stop, nor on the 3H
([`boards_with_update_loader.rs`](tests/boards_with_update_loader.rs)).

[`tests/sensor_bus.rs`](tests/sensor_bus.rs) holds an I2C bus blocked, through a start too,
and interrupts transfers anywhere. [`tests/main_loop_timing.rs`](tests/main_loop_timing.rs)
is for all but the 3H. It measures the gap between supervisor feeds under load and checks that
the hardware gate stops the clock even with all interrupts masked.

## 3H scenarios

| Topic | Files | What to inspect |
| --- | --- | --- |
| Startup | [Smoke](tests/smoke.rs), [handoff](tests/handoff.rs), [boot attempts](tests/boot_attempt.rs) | Startup and runtime vectors, clocks, pins, log output, inherited state, healthy mark and recovery |
| Motor | [Safety](tests/safety.rs), [fault stop](tests/fault_stop.rs), [supervisor deadline](tests/supervisor_deadline.rs) | Door response, stall retries, latch, clock gating, missing supervisor ticks and faults before and after the healthy mark |
| Host | [Link](tests/link.rs), [events](tests/events.rs), [update](tests/update.rs) | MIIO identity, [service 91](../../docs/MIIO_EXTENSIONS.md), host loss, door events, stall mask, update flag and reset request |
| Sensing | [Particles](tests/particles.rs), [climate](tests/climate.rs) | Frame integrity, freshness, recovery, Auto demand and interlocks during a sensor flood |
| Storage | [EEPROM](tests/settings_memory.rs), [filter](tests/filter.rs) | Two-pass reads, delayed start, bad images, wear rates and exhausted filters |
| Panel | [Button and touch](tests/key_sampling.rs), [gestures](tests/gestures.rs), [buzzer](tests/buzzer.rs), [display](tests/display.rs) | Key timing, lock and reset gestures, tones, panel startup, [pixel comparisons](../golden/ui/), pairing and identify |
| AutoCurve | [Curve](tests/curve.rs) | [Curve](../../docs/AUTO_CURVE.md) reports, restart and the speeds of the unit |

The [update with the ESP32](../../docs/END_TO_END_SIMULATION.md)
is a separate test in the companion repository.

## Elite, 4, 4 Pro and Smartmi

[`tests/four_boards/`](tests/four_boards/main.rs) starts each board for every scenario. Its
`main.rs` says which scenario is for which board.

1. Establish MIIO, select Sleep and compare timer registers, display
   traffic, saved settings and contact stops. On 4 and 4 Pro the filter
   door and top grille emit distinct events.
2. Feed H44 sensor frames while MIIO is active. Check Elite touch and the
   coarse-index calculation, 4 family Favorite settings and 4 Pro aliases,
   or Smartmi gestures, gas readings and humidity compensation.
3. Restore saved power and offer `down update_fw`. Check that the motor
   stops, the sampled flash word at `0x08008000` is unchanged and no second
   model announcement appears. The 4, 4 Pro and Smartmi reset into their loader, the
   Elite prepares to take the file.
4. Run with every device sending at its own pace.

On the 4 and 4 Pro more scenarios cover the particle sensor's supply, doors and
lid, the limit without a readable filter tag, the use written to the tag and the
air-quality light. [`tests/four_pro.rs`](tests/four_pro.rs) adds the 4 Pro's tones, failed
starts, watchdog, and starts from an inherited state and behind a loader that uses all of
RAM.

The Elite writes a new application itself. [`tests/elite.rs`](tests/elite.rs) sends it
files, whole, damaged, disturbed on the way and cut off, and checks what is left in the
flash for its loader: the file, and a mark only behind a whole and right one.

The [board register probe](../../mcu/boards/purifier-boards/PORTS.md)
covers additional pin, timer, feedback and interrupt behaviour. None of these
scenarios runs a manufacturer bootloader.

## Deliberate defects

Each file in [`defects/`](defects/) is a patch with one defect. Its header names
one or more boards, the suite (a file in `tests/`), and the scenarios that must fail, by their
function names, each with the message it must fail with. A shared patch runs once per listed board.
`{board}` in a scenario or message expands to its board id. Shards use separate working directories.
`sim-defects` copies the sources into `target/defects`, applies the patch, builds
the copy with the ordinary command and runs the scenarios the header names. They
must pass without the defect first. A name that no scenario has, another failure or a setup
error does not count. A patch that does not apply stops the run. The copy is
marked, and `pack` refuses it.
`--only` accepts comma-separated names and cannot be combined with `--shard`.
