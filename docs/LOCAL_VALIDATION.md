# Validate the purifier controllers locally

These commands start from the root of `Xiaomi-STM32-Embassy`. Use
the [Rust toolchain](../mcu/rust-toolchain.toml) for the application,
stand-ins and simulator. Device captures are optional.

## Host tests, Arm build and packing

Install `flip-link` as described in the [quick start](../README.md#build-a-controller).
Host tests and lint run alongside the board builds. The [board reference](BUILD_TARGETS.md)
lists the ELF paths. The optional [register probe](../mcu/boards/purifier-boards/PORTS.md)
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
    file="$board.bin"
    if [ "$board" = mb3 ]; then file=app-3h.slot.bin; fi
    cargo xtask verify --board "$board" "target/pack/$file"
  done
)
```

The dependency checks run separately through `cargo deny --locked check`
and `cargo audit` in `mcu/`.

## Test the packed 3H application

Build the packed image as above. The [loader suite](../sim/stock-bootloader/README.md)
shares its Cargo manifest and CortexSim revision with the board simulations.

```sh
(cd sim/standin && cargo build --release --locked)
(cd sim/cortexsim && cargo test --locked --release --test bootloader)
```

Tests marked ignored need a [private capture](../sim/stock-bootloader/README.md#private-capture).
With `AP3H_STOCK_FLASH` set to the absolute path of the flash image, run
`cargo test --release --locked --test bootloader -- --include-ignored` from
`sim/cortexsim/`. A missing input fails the selected tests.

## Simulation

The [scenarios](../sim/cortexsim/README.md) are Rust tests. Cargo fetches
CortexSim at the pinned revision on the first run. Nothing else is installed.

```sh
(cd mcu && XTASK_LOCKED=1 cargo xtask sim --board mb3)
(cd mcu && XTASK_LOCKED=1 cargo xtask sim --board meb1)
```

Substitute `mb5`, `vb4` or `za1` for `meb1` to run each other model.
The [deliberate defects](../sim/cortexsim/README.md#deliberate-defects) run with
`cargo xtask sim-defects` from `mcu/`.
To reproduce a single CI shard, pass `--shard 1/8` through `--shard 8/8`.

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
