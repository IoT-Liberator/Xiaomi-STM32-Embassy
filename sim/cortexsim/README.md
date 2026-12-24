# Firmware scenarios on CortexSim

The five purifier applications run here on [CortexSim](https://github.com/IoT-Liberator/CortexSim),
a Cortex-M simulator with models of the boards. The scenarios are Rust
tests in virtual time, with synthetic peripherals and a MIIO peer. The
[simulation guide](../../docs/SIMULATION.md) explains what they can
establish, and [CI coverage](../../docs/CI.md) what runs automatically.

## Run

From `mcu/`, with the [firmware toolchain](../../docs/LOCAL_VALIDATION.md):

```sh
cargo xtask sim                       # 3H, all variants
cargo xtask sim --board meb1          # or mb5, vb4, za1
cargo xtask sim-mutants               # or --only NAME, --shard 1/4
```

`xtask` builds the images, names them in the environment
([`tests/common/mod.rs`](tests/common/mod.rs)) and starts `cargo test` in this
directory. Arguments for `cargo test` go after `--`. The run fails when a
variant is missing. A scenario also fails when the firmware uses a register
or an address that the simulator does not model.

The simulator's revision is fixed in [`Cargo.toml`](Cargo.toml) and
`Cargo.lock`. Its models and their own tests live in its repository.

## 3H scenarios

| Topic | Files | What to inspect |
| --- | --- | --- |
| Startup | [Smoke](tests/smoke.rs), [handoff](tests/handoff.rs), [boot attempts](tests/bootattempt.rs) | Startup and runtime vectors, clocks, pins, log output, inherited state, healthy mark and recovery |
| Motor | [Safety](tests/safety.rs), [fault injection](tests/fault.rs) | Door response, stall retries, latch, clock gating, missing supervisor ticks and faults before and after the healthy mark |
| Host | [Link](tests/link.rs), [events](tests/events.rs), [update](tests/update.rs) | MIIO identity, [service 91](../../docs/MIIO_EXTENSIONS.md), host loss, door events, stall mask, update flag and reset request |
| Sensing | [Particles](tests/pm.rs), [climate](tests/climate.rs) | Frame integrity, freshness, recovery, Auto demand and interlocks during a sensor flood |
| Storage | [EEPROM](tests/nv.rs), [filter](tests/filter.rs) | Two-pass reads, delayed start, bad images, wear rates and exhausted filters |
| Panel | [Button and touch](tests/keys.rs), [input](tests/input.rs), [buzzer](tests/buzzer.rs), [display](tests/display.rs) | Key timing, lock and reset gestures, tones, panel startup, [pixel comparisons](../golden/ui/), pairing and identify |
| AutoCurve | [Curve](tests/curve.rs) | [Forced simulation](../../docs/AUTO_CURVE.md) with synthetic anchors and MIIO curve writes |

The run builds variants for unknown motor parameters, fault injection, the
forced curve and the optional brake. Motor and fault scenarios run on both
the clock-only and the brake build. The [update with the ESP32](../../docs/END_TO_END_SIMULATION.md)
is a separate test in the companion repository.

## Elite, 4, 4 Pro and Smartmi

[`tests/products.rs`](tests/products.rs) starts each board twice for every
scenario: from the ELF, and from the program in the verified
[transfer file](../../docs/IMAGE_FORMAT.md) without ELF metadata.

1. Establish MIIO, select Sleep and compare timer registers, display
   traffic, saved settings and contact stops. On 4 and 4 Pro the filter
   door and top grille emit distinct events.
2. Feed H44 sensor frames while MIIO is active. Check Elite touch and the
   coarse-index calculation, 4 family Favorite settings and 4 Pro aliases,
   or Smartmi gestures, gas readings and humidity compensation.
3. Restore saved power and offer `down update_fw`. Check that the motor
   stops, the sampled flash word at `0x08008000` is unchanged and no second
   model announcement appears. These targets stay in update hold until reset.
4. Run with every device sending at its own pace.

On the 4 and 4 Pro more scenarios cover the particle sensor's supply, doors and
lid, the limit without a readable filter tag, the use written to the tag and the
air-quality light. [`tests/pro.rs`](tests/pro.rs) adds the 4 Pro's tones, failed
starts, faults, watchdog, start from an inherited state and the hand-over to the
loader, for which `xtask` builds a second image. The [board register probe](../../mcu/boards/purifier-ports/PORTS.md)
covers additional pin, timer, feedback and interrupt behaviour. None of these
scenarios runs a manufacturer bootloader.

## 3H mutation tests

`sim-mutants` builds a variant for each [registered change](../../mcu/xtask/src/mutants.rs)
and runs the scenarios that must reject it. The named scenario has to fail
with the named message: another failure, or a setup error, does not count.
`--only` accepts comma-separated names and cannot be combined with `--shard`.

## Origin

The scenarios were ported from Robot Framework suites on Renode, with their
names, steps and failure messages. Comments that mention a `.robot` file or
Renode explain where a waiting time comes from. The differences and their
reasons are in CortexSim's
[comparison](https://github.com/IoT-Liberator/CortexSim/blob/main/docs/RENODE_COMPARISON.md).
