# Continuous integration

The [workflows](../.github/workflows/) run on Ubuntu 24.04. Each also
supports manual dispatch. For developer commands and dependencies, see
[local validation](LOCAL_VALIDATION.md).

| Workflow | Automatic triggers | Coverage |
| --- | --- | --- |
| [Rust MCU workspace](../.github/workflows/rust.yml) | Pull requests and pushes to `main` | Format, Clippy for all boards, host and [artwork generator](../mcu/crates/ui/assets/README.md) tests, 3H Arm build, size, packaging, vectors, boot harness, dependency policies and advisories |
| [Stock bootloader emulation](../.github/workflows/stockboot.yml) | Changes to the simulator manifest or lockfile, the loader tests, the shared scenario harness, the stand-ins or the workflow in a PR or a push to `main`, plus changes to [the bootloader reference](STOCK_BOOTLOADER.md) in a PR | 3H reset and transfer scenarios with the [stand-ins](../sim/standin/README.md). Compiles the five original firmware startup cases. |
| [CortexSim simulation](../.github/workflows/cortexsim.yml) | Pull requests and pushes to `main` | Packed application scenarios, ELF register checks and deliberate defects |

## Simulation coverage

The [CortexSim workflow](../.github/workflows/cortexsim.yml) runs thirteen jobs on
every pull request and every push to `main`.

One job per board runs `cargo xtask sim --board <board>`: it packs the image,
prints its SHA-256 and runs the [scenarios](../sim/cortexsim/README.md) on that
file. It then runs the [register probe](../mcu/boards/purifier-boards/PORTS.md)
on that board's release ELF. The eight `defects` jobs share the [deliberate defects](../sim/cortexsim/README.md#deliberate-defects).
A defect that no longer applies to the sources fails the job. The separate
[artwork workspace](../mcu/crates/ui/assets/README.md) gets formatting,
Clippy and host tests in the Rust workflow. CI uses no release key and
publishes no firmware release.

The workspace job keeps the 3H ELF for a week as an artifact, for debugging.
**Never install an ELF.** A release requires a [signed copy](IMAGE_FORMAT.md#signed-copies)
of a file [tested on a unit](UNITS.md).

## Scope of the results

The [3H loader tests](../sim/stock-bootloader/README.md#public-tests)
share the `bootloader` target. The MCU workflow selects `application::`
on the freshly packed slot. The stock bootloader workflow skips this group
and runs the other public tests with [stand-ins](../sim/standin/README.md).
Private loader comparisons are ignored. The same workflow compiles the
[`stock` target](../sim/stock-bootloader/README.md#original-firmware-startup)
with `--no-run`. CI supplies no original firmware images and runs none of
those five private cases. No job tests a physical unit.

The [ESP32 companion](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter)
owns the [host sender](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter/blob/main/.github/workflows/cortexsim-e2e.yml)
and [esp-emu](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter/blob/main/.github/workflows/cortexsim-emu.yml)
workflows. They use the companion's [pinned MCU revision](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter/blob/main/mcu-revision.txt).
See [two-processor coverage](END_TO_END_SIMULATION.md).
