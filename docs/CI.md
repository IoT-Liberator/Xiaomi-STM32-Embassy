# Continuous integration

The [workflows](../.github/workflows/) run on Ubuntu 24.04. Each also
supports manual dispatch. For developer commands and dependencies, see
[local validation](LOCAL_VALIDATION.md).

| Workflow | Automatic triggers | Coverage |
| --- | --- | --- |
| [Rust MCU workspace](../.github/workflows/rust.yml) | Pull requests and pushes to `main` | Format, Clippy, host tests, 3H Arm release build, size, packaging, vectors, boot harness, dependency policies and advisories |
| [Stock bootloader emulation](../.github/workflows/stockboot.yml) | Changes to the harness or workflow in a PR or a push to `main`, plus changes to [the bootloader reference](STOCK_BOOTLOADER.md) in a PR | Python and Unicorn model tests with private capture lookup disabled |
| [CortexSim simulation](../.github/workflows/cortexsim.yml) | Pull requests and pushes to `main` | 3H firmware scenarios, signed simulator transfers for the four other models and the registered 3H mutants |

## Simulation coverage

The [CortexSim workflow](../.github/workflows/cortexsim.yml) runs six jobs on
every pull request and every push to `main`.

The `sim` job runs `cargo xtask sim` for 3H. The `products` job
builds Elite, 4, 4 Pro and Smartmi, signs their simulator manifests with
a temporary test key and boots each verified payload in its [board
scenarios](../sim/cortexsim/README.md). See [signed simulator transfers](IMAGE_FORMAT.md#signed-simulator-transfers)
for the local commands. Host tests exercise the Matter simulator envelope
with synthetic containers. The four `mutants` jobs share the
[registered changes](../mcu/xtask/src/mutants.rs), each of which a scenario
must reject. CI uses no release key.

## Scope of the results

The [bootloader harness](../sim/stock-bootloader/README.md) skips private
capture cases when the bundle is absent. The [stand-ins](../sim/standin/README.md)
supply synthetic firmware for separate integration tests. A passing CI
run does not imply a hardware test or a run of every model.

The [ESP32 companion](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter)
owns the [host sender](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter/blob/main/.github/workflows/cortexsim-e2e.yml)
and [esp-emu](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter/blob/main/.github/workflows/cortexsim-emu.yml)
workflows. They use the companion's [pinned MCU revision](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter/blob/main/mcu-revision.txt).
See [two-processor coverage](END_TO_END_SIMULATION.md).
