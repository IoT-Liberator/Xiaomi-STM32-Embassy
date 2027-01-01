# Validate the appliance controllers locally

These commands start from the root of `Xiaomi-STM32-Embassy`. Use
the [Rust toolchain](../../mcu/rust-toolchain.toml) for the application,
stand-ins and simulator. Host tests and packing call `openssl` on `PATH`.
The deliberate defects use Git and `patch`. Device captures are optional.

## Host tests, Arm build and packing

Install `flip-link` as described in the [quick start](../../README.md#build-a-controller).
Host tests and lint run alongside the board builds. The [board reference](../development/build-targets.md)
lists the ELF paths. The [register probe](../../mcu/boards/purifier-boards/PORTS.md)
reads all five OLED ELFs by default to check compiled pins, clock divisors
and motor timing. Pass the three segment selectors to check their clock
divisors and deadline separately.

```sh
(
  cd mcu
  set -e
  export XTASK_LOCKED=1
  cargo xtask fmt --check
  cargo xtask lint
  cargo xtask test
  for board in mb3 meb1 mb5 vb4 za1 mb4 mb4a rmb1
  do
    cargo xtask build --board "$board"
    cargo xtask size --board "$board"
    cargo xtask faults --board "$board"
    cargo xtask pack --board "$board"
    cargo xtask verify --board "$board" "target/pack/$board.bin"
  done
  cargo run --manifest-path ../sim/cortexsim/Cargo.toml --release --locked --example check_elf
  cargo run --manifest-path ../sim/cortexsim/Cargo.toml --release --locked --example check_elf -- mb4 mb4a rmb1
)
```

The [artwork generator](../../mcu/crates/ui/assets/README.md) is a separate
workspace. To run its CI checks from the repository root, use

```sh
(
  cd mcu/crates/ui/assets
  set -e
  cargo fmt --check
  cargo clippy --locked --all-targets -- -D warnings
  cargo test --locked
)
```

The dependency checks run separately through `cargo deny --locked check`
and `cargo audit` in `mcu/`.

## Segment display controllers

[Pack all three segment controllers](../../sim/cortexsim/firmware/segmented/README.md) and run their public
scenarios with `sim/cortexsim/firmware/segmented/test.sh`. The [private comparison](../../sim/comparison/README.md)
uses the same candidate build command and verifies every reference digest.

## Smartmi fans and humidifier

The [fan](../apps/fan/README.md) and [humidifier](../apps/humidifier/README.md) host tests run as part of
`cargo xtask test`. To run just the Smartmi applications, boards and link, use

```sh
(cd mcu && cargo test --locked -p fan -p fan-boards -p humidifier -p humidifier-boards -p smartmi-link)
```

The [simulation-only ARMv6-M probe](../../sim/cortexsim/firmware/fan_humidifier/README.md) runs those
application libraries with a host-supplied reset handoff. The following
commands exercise the probe and test the [comparison rules](../../sim/comparison/smartmi/README.md)
with synthetic inputs. Both run without reference firmware.

```sh
(
  cd mcu
  rustup target add thumbv6m-none-eabi
  cargo test --manifest-path ../sim/cortexsim/Cargo.toml --release --locked --test fan_humidifier
  cargo test --manifest-path ../sim/cortexsim/Cargo.toml --release --locked --example smartmi-reference
)
```

For the six pinned Smartmi reference images, follow the
[private comparison instructions](../../sim/comparison/smartmi/README.md#public-and-private-execution)
on a trusted runner.

## Particle protocol and diagnostic access

From `mcu/`, run the shared receiver and capture tests, the LAN client's
synthetic tests and the isolated ARM diagnostic probe.

```sh
cargo test --locked -p drv-pms -p particle-diagnostics -p purifier
cargo test --locked --manifest-path ../tools/sensor/Cargo.toml
bash ../sim/cortexsim/firmware/particle-diagnostics/test.sh
```

[Sensor scenarios](../../sim/cortexsim/tests/particles.rs) use the ordinary
OLED builds. The [segmented suite](../../sim/cortexsim/tests/segmented.rs)
runs the same Cubic exchange on the three polled profiles. The
[SRAM probe](../../sim/cortexsim/firmware/particle-diagnostics/README.md)
separates active tests from the radio-facing firmware. The current
[LAN bridge](../protocols/service-91/particle-diagnostics.md) cannot authorize transmission.

## Original firmware and the 3H loader

Both targets share the simulator manifest. Run the following commands
from `mcu/` so rustup selects the firmware toolchain.

| Question | Command | Inputs |
| --- | --- | --- |
| Does original firmware start and poll the host? | `cargo test --manifest-path ../sim/cortexsim/Cargo.toml --release --locked --test stock -- --ignored --exact mb3 meb1 mb5 vb4 za1 mb4 mb4a rmb1` | [One private image per selected board](../../sim/stock-bootloader/README.md#original-firmware-startup). Keep just `vb4` after `--exact` for the 4 Pro. |
| How does the 3H loader select, update and recover a slot? | `cargo test --manifest-path ../sim/cortexsim/Cargo.toml --release --locked --test bootloader` | Packed 3H application and [locally built stand-ins](../../sim/standin/README.md#local-build-and-tests) |
| Does the captured 3H loader match those observations? | Append `-- --include-ignored` to the bootloader command | Same public inputs and [a 512 KiB 3H flash capture](../../sim/stock-bootloader/README.md#private-capture) |

A selected private case fails if its input is unavailable. The board
simulations below need none of these private inputs.

## Simulation

The [scenarios](../../sim/cortexsim/README.md) are Rust tests. Cargo fetches
CortexSim at the pinned revision on the first run.

```sh
(cd mcu && XTASK_LOCKED=1 cargo xtask sim --board mb3)
(cd mcu && XTASK_LOCKED=1 cargo xtask sim --board meb1)
```

Substitute `mb5`, `vb4` or `za1` for the other OLED profiles. Use
`mb4`, `mb4a` or `rmb1` for [segment profiles](functions.md#3c-and-4-lite).
The [deliberate defects](../../sim/cortexsim/README.md#deliberate-defects) run with
`cargo xtask sim-defects` from `mcu/`.
To reproduce a single OLED CI shard, pass `--shard 1/8` through `--shard 8/8`.
Run `cargo xtask sim-defects --segmented` separately for the [3C and 4 Lite
polled profiles](../../sim/cortexsim/firmware/segmented/README.md#deliberate-defects).
The four panel shards use `--shard 1/4` through `--shard 4/4`. For one shared driver
fault, use `--only cubic-wrong-wake` once with each panel family. For a panel-only
fault, use its relative path, e.g. `--segmented --only segmented/keys-ignore-lock`.

## Alternative execution and clocks

From the repository root, run the [configuration trial](../../sim/cortexsim/configuration_trial.sh)
with an existing scratch directory. It copies the build inputs into a
temporary subdirectory. At the nominal 56 MHz it switches the buffered
control pass to cooperative polling. With the production event schedule
restored it changes the AC-M6-B01 clock declaration to 48 MHz and 96 MHz
in turn. It packs and verifies each image. The register probe
uses independent expectations for each frequency. The selected scenarios
check startup, panel I/O, buzzer, UART, scheduling and motor protection.
The trial uses the same product and leaves the production declaration
untouched. It provides simulator evidence for the tested frequencies.

```sh
sh sim/cortexsim/configuration_trial.sh "$SCRATCH_DIR"
```

## ESP32 sender and esp-emu

Use [the companion setup guide](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter/blob/main/sim/e2e/README.md)
from the **ESP32 checkout** for these tests. Set `MCU_ROOT` to the absolute
path of the companion’s pinned STM32 fixture checkout. Compare its revision with the one used in CI
from the ESP32 repository root.

```sh
export MCU_ROOT="$(cd ../Xiaomi-STM32-Embassy && pwd)"
git -C "$MCU_ROOT" rev-parse HEAD
cat mcu-revision.txt
```

For the test using esp-emu, the ESP32 checkout supplies the host
runtime, the ESP-IDF project and the firmware signing tools. The
[paired launcher](../simulation/paired-controllers.md#run-the-paired-tests)
sets `MCU_APP_ROOT` and `MCU_STANDIN_ROOT` to the STM32 revision under test.
Both default to the fixture checkout in standalone companion runs. See [the scenarios](../simulation/paired-controllers.md#serial-timing-and-image-handoff)
for the scope of the simulation.
