# Validate the purifier controllers locally

These commands start from the root of `Xiaomi-STM32-Embassy`. They
use the [Rust toolchain](../mcu/rust-toolchain.toml) and a local
Python 3.11 virtual environment. The manufacturer images, a real device
identity and a hardware probe are unnecessary for these tests.

## Host tests, Arm build and packing

Install `flip-link` as described in the [quick start](../README.md#build-a-controller).
The host tests include all profiles. The default firmware commands
build and check 3H, as in the [Rust workflow](CI.md).

```sh
(
  cd mcu
  set -e
  export XTASK_LOCKED=1
  cargo xtask fmt --check
  cargo xtask lint
  cargo xtask test
  cargo xtask build --release
  cargo xtask size
  cargo xtask pack
  cargo xtask faults
)
```

The dependency checks run separately through `cargo deny --locked check`
and `cargo audit` in `mcu/`.

## Check the four emulator targets

Run the following loop from `mcu/`. The [board reference](BUILD_TARGETS.md)
lists the ELF paths. The optional [register probe](../mcu/boards/purifier-ports/PORTS.md)
uses all four release ELFs and tests the compiled pin and timing configuration.

```sh
export XTASK_LOCKED=1
for board in meb1 mb5 vb4 za1
do
    cargo xtask lint --board "$board"
    cargo xtask pack --board "$board"
    cargo xtask verify --board "$board" "target/pack/$board.sim.bin"
done
```

Return to the repository root for the Python examples.

## Test the packed 3H application

Activate a Python 3.11 virtual environment. Use the same environment
for the Renode tests below. Use the pinned Unicorn version from the
[requirements file](../sim/stock-bootloader/requirements.txt).

```sh
python3 -m pip install --require-hashes --no-deps -r sim/stock-bootloader/requirements.txt
(
  cd sim/stock-bootloader
  export AP3H_EVIDENCE_SEARCH=0
  export AP3H_PACKED_IMAGE="$PWD/../mcu/target/pack/app-3h.slot.bin"
  python3 -m pytest -q -rs tests/test_packed_image.py tests/test_boot_attempt.py
)
```

The cases that need device captures show up as skipped when the private
bundle is absent. To exercise the synthetic bootloader too, run

```sh
(cd sim/standin && cargo build --release --locked)
(cd sim/stock-bootloader && AP3H_EVIDENCE_SEARCH=0 python3 -m pytest -q -rs tests/test_standin.py)
```

## Renode simulation

Install Renode 1.16.1 and point `RENODE_TEST` at its `renode-test`
executable if needed. The [simulation guide](../sim/renode/README.md)
lists the supported suites and the report locations.

```sh
python3 -m pip install --require-hashes --no-deps -r sim/renode/requirements.txt
cargo install defmt-print --locked --version 1.2.0
(cd mcu && XTASK_LOCKED=1 cargo xtask sim --board mb3)
(cd mcu && XTASK_LOCKED=1 cargo xtask sim --board meb1)
```

Substitute `mb5`, `vb4` or `za1` for `meb1` to run each other model.
The longer 3H mutation suite runs with `cargo xtask sim-mutants` from
`mcu/`. To reproduce a single CI shard, pass `--shard 1/4`, `--shard 2/4`,
`--shard 3/4` or `--shard 4/4`.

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

For the test using esp-emu, the ESP32 checkout supplies the Python
runtime, the ESP-IDF project and the firmware signing tools. The STM32
checkout supplies the Renode models and stand-ins. See [the scenarios](END_TO_END_SIMULATION.md#serial-timing-and-image-handoff)
for the scope of the simulation.
