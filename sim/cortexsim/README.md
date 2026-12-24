# Firmware scenarios on CortexSim

The five purifier applications run here on [CortexSim](https://github.com/IoT-Liberator/CortexSim),
a Cortex-M simulator with models of the boards. The scenarios are Rust
tests in virtual time, with synthetic peripherals and a MIIO peer. The
[simulation guide](../../docs/SIMULATION.md) explains what they can
establish, and [CI coverage](../../docs/CI.md) what runs automatically.

## Run

From `mcu/`, with the [firmware toolchain](../../docs/LOCAL_VALIDATION.md):

```sh
cargo xtask sim                       # 3H
cargo xtask sim --board meb1          # or mb5, vb4, za1
cargo xtask sim-mutants               # or --only NAME, --shard 1/4
```

`xtask` packs the image of the board, prints its SHA-256 and runs the scenarios on
that file, the bytes that go onto a unit. The ELF beside it gives the names of
symbols and log messages ([`tests/common/mod.rs`](tests/common/mod.rs),
[`tests/image/mod.rs`](tests/image/mod.rs)). Arguments for `cargo test` go after
`--`. A scenario also fails when the firmware uses a register or an address that
the simulator does not model.

Unusual states are made from outside: a silent sensor, a noisy EEPROM, a panic, a
hang, a lost interrupt. The firmware has no code for the tests.

The simulator's revision is fixed in [`Cargo.toml`](Cargo.toml) and
`Cargo.lock`. Its models and their own tests live in its repository.

## All models

[`tests/functions.rs`](tests/functions.rs) reads the [table of functions](../../docs/FUNCTIONS.md)
and tries every row. What the table promises must work, and what it leaves out
must be missing for the reason given there. A new function goes into the table
and into this test.

## 3H scenarios

| Topic | Files | What to inspect |
| --- | --- | --- |
| Startup | [Smoke](tests/smoke.rs), [handoff](tests/handoff.rs), [boot attempts](tests/bootattempt.rs) | Startup and runtime vectors, clocks, pins, log output, inherited state, healthy mark and recovery |
| Motor | [Safety](tests/safety.rs), [fault injection](tests/fault.rs) | Door response, stall retries, latch, clock gating, missing supervisor ticks and faults before and after the healthy mark |
| Host | [Link](tests/link.rs), [events](tests/events.rs), [update](tests/update.rs) | MIIO identity, [service 91](../../docs/MIIO_EXTENSIONS.md), host loss, door events, stall mask, update flag and reset request |
| Sensing | [Particles](tests/pm.rs), [climate](tests/climate.rs) | Frame integrity, freshness, recovery, Auto demand and interlocks during a sensor flood |
| Storage | [EEPROM](tests/nv.rs), [filter](tests/filter.rs) | Two-pass reads, delayed start, bad images, wear rates and exhausted filters |
| Panel | [Button and touch](tests/keys.rs), [input](tests/input.rs), [buzzer](tests/buzzer.rs), [display](tests/display.rs) | Key timing, lock and reset gestures, tones, panel startup, [pixel comparisons](../golden/ui/), pairing and identify |
| AutoCurve | [Curve](tests/curve.rs) | [Curve](../../docs/AUTO_CURVE.md) reports, restart and the speeds of the unit |

The [update with the ESP32](../../docs/END_TO_END_SIMULATION.md)
is a separate test in the companion repository.

## Elite, 4, 4 Pro and Smartmi

[`tests/products.rs`](tests/products.rs) starts each board for every scenario.

1. Establish MIIO, select Sleep and compare timer registers, display
   traffic, saved settings and contact stops. On 4 and 4 Pro the filter
   door and top grille emit distinct events.
2. Feed H44 sensor frames while MIIO is active. Check Elite touch and the
   coarse-index calculation, 4 family Favorite settings and 4 Pro aliases,
   or Smartmi gestures, gas readings and humidity compensation.
3. Restore saved power and offer `down update_fw`. Check that the motor
   stops, the sampled flash word at `0x08008000` is unchanged and no second
   model announcement appears. The 4 Pro resets into its loader, the others stay
   in update hold.
4. Run with every device sending at its own pace.

On the 4 and 4 Pro more scenarios cover the particle sensor's supply, doors and
lid, the limit without a readable filter tag, the use written to the tag and the
air-quality light. [`tests/pro.rs`](tests/pro.rs) adds the 4 Pro's tones, failed
starts, faults, watchdog, start from an inherited state and the hand-over to the
loader. The [board register probe](../../mcu/boards/purifier-ports/PORTS.md)
covers additional pin, timer, feedback and interrupt behaviour. None of these
scenarios runs a manufacturer bootloader.

## Deliberate defects

Each file in [`mutants/`](mutants/) is a patch with one defect. Its header names
the board, the suite, and the scenarios that must fail with their messages.
`sim-mutants` copies the sources into `target/defects`, applies the patch, builds
the copy with the ordinary command and runs the scenarios the header names. They
must pass without the defect first. A name that no scenario has, another failure or a setup
error does not count. A patch that no longer applies stops the run. The copy is
marked, and `pack` refuses it.
`--only` accepts comma-separated names and cannot be combined with `--shard`.
