# Validate the appliance controllers locally

These commands start from the root of `Xiaomi-STM32-Embassy`. Use
the [Rust toolchain](../mcu/rust-toolchain.toml) for the application,
stand-ins and simulator. Host tests and packing call `openssl` on `PATH`.
The deliberate defects use Git and `patch`. Device captures are optional.

## Host tests, Arm build and packing

Install `flip-link` as described in the [quick start](../README.md#build-a-controller).
Host tests and lint run alongside the board builds. The [board reference](BUILD_TARGETS.md)
lists the ELF paths. The [register probe](../mcu/boards/purifier-boards/PORTS.md)
reads all five release ELFs to check the compiled pin and timing configuration.

```sh
(
  cd mcu
  set -e
  export XTASK_LOCKED=1
  cargo xtask fmt --check
  cargo xtask lint
  cargo xtask test
  for board in mb3 meb1 mb5 vb4 za1
  do
    cargo xtask build --board "$board"
    cargo xtask size --board "$board"
    cargo xtask faults --board "$board"
    cargo xtask pack --board "$board"
    cargo xtask verify --board "$board" "target/pack/$board.bin"
  done
  cargo run --manifest-path ../sim/cortexsim/Cargo.toml --release --locked --example check_elf
)
```

The [artwork generator](../mcu/crates/ui/assets/README.md) is a separate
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

[Build the simulation ELFs](../sim/segmented/README.md) and run their public
scenarios with `sim/segmented/test.sh`. The [private comparison](../sim/comparison/README.md)
uses the same candidate build command and verifies every reference digest.

## Smartmi fans and humidifier

The [fan](FAN.md) and [humidifier](HUMIDIFIER.md) host tests run as part of
`cargo xtask test`. The [Smartmi gallery](SMARTMI_GALLERY.md) renders the
application state on the host. Its test checks that the committed views
match the renderer. [Regenerate the views](SMARTMI_GALLERY.md#regenerate-the-gallery)
when changing an illustrated session.

```sh
(cd mcu && cargo test --locked -p fan -p fan-boards -p humidifier -p humidifier-boards -p smartmi-link)
(cd mcu && cargo test --locked -p smartmi-gallery)
```

The [simulation-only ARMv6-M probe](../sim/f0/README.md) runs those
application libraries with a host-supplied reset handoff. The following
commands exercise the probe and test the [comparison rules](../sim/f0/comparison/README.md)
with synthetic inputs. Both run without reference firmware.

```sh
(
  cd mcu
  rustup target add thumbv6m-none-eabi
  cargo test --manifest-path ../sim/cortexsim/Cargo.toml --release --locked --test f0
  cargo test --manifest-path ../sim/cortexsim/Cargo.toml --release --locked --example smartmi-reference
)
```

For the six pinned Smartmi reference images, follow the
[private comparison instructions](../sim/f0/comparison/README.md#public-and-private-execution)
on a trusted runner.

## Original firmware and the 3H loader

Both targets share the simulator manifest. Run the following commands
from `mcu/` so rustup selects the firmware toolchain.

| Question | Command | Inputs |
| --- | --- | --- |
| Does original firmware start and poll the host? | `cargo test --manifest-path ../sim/cortexsim/Cargo.toml --release --locked --test stock -- --ignored` | [One private image per selected board](../sim/stock-bootloader/README.md#original-firmware-startup). Append a selector such as `vb4` for one model. |
| How does the 3H loader select, update and recover a slot? | `cargo test --manifest-path ../sim/cortexsim/Cargo.toml --release --locked --test bootloader` | Packed 3H application and [locally built stand-ins](../sim/standin/README.md#local-build-and-tests) |
| Does the captured 3H loader match those observations? | Append `-- --include-ignored` to the bootloader command | Same public inputs and [a 512 KiB 3H flash capture](../sim/stock-bootloader/README.md#private-capture) |

A selected private case fails if its input is unavailable. The board
simulations below need none of these private inputs.

## Simulation

The [scenarios](../sim/cortexsim/README.md) are Rust tests. Cargo fetches
CortexSim at the pinned revision on the first run.

```sh
(cd mcu && XTASK_LOCKED=1 cargo xtask sim --board mb3)
(cd mcu && XTASK_LOCKED=1 cargo xtask sim --board meb1)
```

Substitute `mb5`, `vb4` or `za1` for `meb1` to run each other model.
The [deliberate defects](../sim/cortexsim/README.md#deliberate-defects) run with
`cargo xtask sim-defects` from `mcu/`.
To reproduce a single OLED CI shard, pass `--shard 1/8` through `--shard 8/8`.
Run `cargo xtask sim-defects --segmented` separately for the [3C and 4 Lite
simulation profiles](../sim/segmented/README.md#deliberate-defects).

## ESP32 sender and esp-emu

Use [the companion setup guide](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter/blob/main/sim/e2e/README.md)
from the **ESP32 checkout** for these tests. Set `MCU_ROOT` to the absolute
path of the STM32 checkout. Compare its revision with the one used in CI
from the ESP32 repository root.

```sh
export MCU_ROOT="$(cd ../Xiaomi-STM32-Embassy && pwd)"
git -C "$MCU_ROOT" rev-parse HEAD
cat mcu-revision.txt
```

For the test using esp-emu, the ESP32 checkout supplies the host
runtime, the ESP-IDF project and the firmware signing tools. The STM32
checkout supplies the application and the stand-ins. See [the scenarios](END_TO_END_SIMULATION.md#serial-timing-and-image-handoff)
for the scope of the simulation.
