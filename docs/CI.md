# Continuous integration

The [workflows](../.github/workflows/) run on Ubuntu 24.04. Each also
supports manual dispatch. For developer commands and dependencies, see
[local validation](LOCAL_VALIDATION.md).

| Workflow | Automatic triggers | Coverage |
| --- | --- | --- |
| [Rust MCU workspace](../.github/workflows/rust.yml) | Pull requests and pushes to `main` | Format, Clippy for all boards, host tests, 3H Arm build, size, packaging, vectors, boot harness, dependency policies and advisories |
| [Stock bootloader emulation](../.github/workflows/stockboot.yml) | Changes to the harness or workflow in a PR or a push to `main`, plus changes to [the bootloader reference](STOCK_BOOTLOADER.md) in a PR | Python and Unicorn model tests with private capture lookup disabled |
| [CortexSim simulation](../.github/workflows/cortexsim.yml) | Pull requests and pushes to `main` | The scenarios of each model on its packed file, signed simulator transfers and the deliberate defects |

## Simulation coverage

The [CortexSim workflow](../.github/workflows/cortexsim.yml) runs ten jobs on
every pull request and every push to `main`.

One job per board runs `cargo xtask sim --board <board>`: it packs the image,
prints its SHA-256 and runs the [scenarios](../sim/cortexsim/README.md) on that
file. The `transfers` job signs simulator manifests with a temporary test key and
checks the [transfer tools](IMAGE_FORMAT.md#signed-simulator-transfers). The four
`mutants` jobs share the [deliberate defects](../sim/cortexsim/README.md#deliberate-defects).
A defect that no longer applies to the sources fails the job. CI uses no release
key and publishes nothing.

The workspace job keeps the 3H ELFs for a week as an artifact, for debugging.
**An ELF is not a file for a unit.** Only the [packed file](BUILD_TARGETS.md#outputs) is.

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
