# Continuous integration

The public [workflows](../.github/workflows/) run on Ubuntu 24.04. Each also
supports manual dispatch. For developer commands and dependencies, see
[local validation](LOCAL_VALIDATION.md).

| Workflow | Automatic triggers | Coverage |
| --- | --- | --- |
| [Rust MCU workspace](../.github/workflows/rust.yml) | Pull requests and pushes to `main` | Format, Clippy for all boards, host, [Smartmi gallery](SMARTMI_GALLERY.md) and [artwork generator](../mcu/crates/ui/assets/README.md) tests, 3H Arm build, size, packaging, vectors, boot harness, dependency policies and advisories |
| [Stock bootloader emulation](../.github/workflows/stockboot.yml) | Changes to the simulator manifest or lockfile, the loader tests, reference comparison files, the shared scenario harness, the stand-ins or the workflow in a PR or a push to `main`, plus changes to [the bootloader reference](STOCK_BOOTLOADER.md) in a PR | 3H reset and transfer scenarios with the [stand-ins](../sim/standin/README.md). Tests inventory and comparison rules on synthetic data. |
| [CortexSim simulation](../.github/workflows/cortexsim.yml) | Pull requests and pushes to `main` | Packed OLED scenarios, ELF register checks, deliberate defects, segmented purifier panel ELFs and Smartmi F0 probe scenarios |
| [Private OEM comparison](../.github/workflows/oem-comparison.yml) | Manual dispatch on protected `main` only | [Eight purifier profiles](../sim/comparison/README.md) and [six Smartmi references](../sim/f0/comparison/README.md) on an isolated runner. No firmware uploads. |

## Simulation coverage

The [CortexSim workflow](../.github/workflows/cortexsim.yml) runs fifteen jobs on
every pull request and every push to `main`.

One job per OLED board runs `cargo xtask sim --board <board>`. It packs the image,
prints its SHA-256 and runs the [scenarios](../sim/cortexsim/README.md) on that
file. It then runs the [register probe](../mcu/boards/purifier-boards/PORTS.md)
on that board's release ELF. The eight `defects` jobs share the [deliberate defects](../sim/cortexsim/README.md#deliberate-defects).
A defect that no longer applies to the sources fails the job. The panel job
builds the [three segmented purifier profiles](../sim/segmented/README.md)
for CortexSim. The `f0` job runs the [Smartmi application probe](../sim/f0/README.md)
and tests the [reference adapter policy](../sim/f0/comparison/README.md)
with synthetic data. The separate [artwork workspace](../mcu/crates/ui/assets/README.md) gets formatting,
Clippy and host tests in the Rust workflow. CI uses no release key and
publishes no firmware release.

The workspace job keeps the 3H ELF for a week as an artifact, for debugging.
**Never install an ELF.** A release requires a [signed copy](IMAGE_FORMAT.md#signed-files)
of a file [tested on a unit](UNITS.md).

## Scope of the results

The [3H loader tests](../sim/stock-bootloader/README.md#public-tests)
share the `bootloader` target. The MCU workflow selects `application::`
on the freshly packed slot. The stock bootloader workflow skips this group
and runs the other public tests with [stand-ins](../sim/standin/README.md).
Public jobs use no original images. The [`stock` target](../sim/stock-bootloader/README.md#original-firmware-startup)
runs its public rule tests and leaves the eight private purifier cases for
the dedicated workflow. The same workflow compares the six Smartmi
references across CA4, ZA3, ZA4 and ZA5 using the shared runner and input
provider. It uses cached Rust dependencies in offline mode and requires a
restricted runner group and authorized input storage. A skipped or unconfigured workflow supplies
no comparison evidence. No job tests a physical unit.

The [ESP32 companion](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter)
owns the [host sender](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter/blob/main/.github/workflows/cortexsim-e2e.yml)
and [esp-emu](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter/blob/main/.github/workflows/cortexsim-emu.yml)
workflows. They use the companion's [pinned MCU revision](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter/blob/main/mcu-revision.txt).
See [two-processor coverage](END_TO_END_SIMULATION.md).
