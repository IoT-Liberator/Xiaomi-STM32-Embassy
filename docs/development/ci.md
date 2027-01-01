# Continuous integration

The public [workflows](../../.github/workflows/) run on Ubuntu 24.04. The
private comparison uses a restricted runner group. Each workflow supports
manual dispatch. For developer commands and dependencies, see
[local validation](../validation/README.md).

| Workflow | Automatic triggers | Coverage |
| --- | --- | --- |
| [Rust MCU workspace](../../.github/workflows/rust.yml) | Pull requests and pushes to `main` | Format, Clippy for the workspace and eight purifier profiles, host and [particle diagnostics client](../../tools/sensor/Cargo.toml) tests, [artwork generator](../../mcu/crates/ui/assets/README.md) tests, Arm build, size, packaging, fault-vector and image checks for all eight purifier profiles, 3H boot harness, dependency policies and advisories |
| [Stock bootloader emulation](../../.github/workflows/stockboot.yml) | Changes under `sim/stock-bootloader/`, `sim/comparison/`, `sim/cortexsim/`, `sim/standin/` or to the workflow in a PR or a push to `main`, plus changes to [the bootloader reference](../firmware/bootloaders.md) in a PR | 3H reset and transfer scenarios with the [stand-ins](../../sim/standin/README.md). Tests inventory and comparison rules on synthetic data. |
| [CortexSim simulation](../../.github/workflows/cortexsim.yml) | Pull requests and pushes to `main` | Packed application scenarios, ELF register checks for all eight profiles, deliberate defects, fan and humidifier tests, particle diagnostics and candidate UART checks |
| [Private OEM comparison](../../.github/workflows/oem-comparison.yml) | Manual dispatch on protected `main` only | [Eight purifier profiles](../../sim/comparison/README.md) and [six Smartmi references](../../sim/comparison/smartmi/README.md) on an isolated runner. No firmware uploads. |

## Simulation coverage

The [CortexSim workflow](../../.github/workflows/cortexsim.yml) uses the
[firmware catalogue](../../mcu/products/purifier/registry.rs) for routine
membership on every pull request and push to `main`. A setup job runs
`cargo xtask catalogue`. The resulting 22 simulation jobs cover eight
board profiles, twelve groups of deliberate defects and two separate
simulations. The [wiring references](../../sim/cortexsim/wiring_reference.rs)
and distribution allowlist are maintained independently.

One job per purifier profile runs `cargo xtask sim --board <board>`. It packs the image,
prints its SHA-256 and runs the [scenarios](../../sim/cortexsim/README.md) on that
file. All eight jobs also run the [register probe](../../mcu/boards/purifier-boards/PORTS.md)
on that board's release ELF. Eight OLED jobs and four segment panel jobs split the
[deliberate defects](../../sim/cortexsim/README.md#deliberate-defects) by profile and scenario suite.
Both families use the same runner. Each named scenario must pass on the unmodified ELF
and fail at its specified assertion after the patch. A patch that no longer applies or
a build error fails the job. Both the OLED
and segment jobs run [candidate UART checks](../../sim/comparison/candidate.sh)
with offline and cloud replies for selectors with a registered reference. The [fan and humidifier job](../../sim/cortexsim/tests/fan_humidifier/main.rs)
exercises the other simulated application families. Its synthetic rule tests use the
[Smartmi comparison runner](../../sim/comparison/smartmi/README.md). A separate
[particle diagnostics job](../../sim/cortexsim/firmware/particle-diagnostics/test.sh)
runs the diagnostic firmware and its CortexSim scenarios. The separate
[artwork workspace](../../mcu/crates/ui/assets/README.md) gets formatting,
Clippy and host tests in the Rust workflow. CI uses no release key and
publishes no firmware release.

For seven days the workspace job keeps all eight ELFs in `mcu-elf-unsigned-dev`.
The separate `mcu-applications-unsigned-dev` artifact contains the complete native
transfer and the extracted program for each selector, a manifest and SHA-256 sums.
See [image formats](../firmware/image-formats.md) for addresses and what the transfer excludes.
These files never enter release assets, OTA channels or mobile catalogs.
**Never install an ELF.** A release requires a [signed copy](../firmware/signing.md#release-eligibility)
of a file [tested on a unit](../validation/units.md).

## Scope of the results

The [3H loader tests](../../sim/stock-bootloader/README.md#public-tests)
share the `bootloader` target. The MCU workflow selects `application::`
on the freshly packed slot. The stock bootloader workflow skips this group
and runs the other public tests with [stand-ins](../../sim/standin/README.md).
The loader job also runs the [assembly and component tests](../../sim/cortexsim/assembly/),
the [4 Pro loader fixture](../../sim/cortexsim/tests/vb4_loader.rs) and
the [stdio registry tests](../../sim/cortexsim/test-server.sh) against
the locked UART probe and all nine advertised assemblies.
Public jobs use no original images. The [`stock` target](../../sim/stock-bootloader/README.md#original-firmware-startup)
runs its public rule tests. The dedicated workflow runs eight paired purifier
comparisons and [25 factory observations](../../sim/comparison/README.md#factory-component-observations).
The same workflow compares the six Smartmi
references across CA4, ZA3, ZA4 and ZA5 using the shared runner and input
provider. It uses cached Rust dependencies in offline mode and requires a
restricted runner group and authorized input storage. A skipped or unconfigured workflow supplies
no comparison evidence. No job tests a physical unit.

The [ESP32 companion](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter)
owns the [host sender](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter/blob/main/.github/workflows/cortexsim-e2e.yml)
and [esp-emu](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter/blob/main/.github/workflows/cortexsim-emu.yml)
workflows. They use the companion's [pinned MCU revision](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter/blob/main/mcu-revision.txt).
See [two-processor coverage](../simulation/paired-controllers.md).
