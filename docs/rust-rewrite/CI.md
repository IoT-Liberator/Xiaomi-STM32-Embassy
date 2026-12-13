# STM32 continuous integration

The three [workflows](../../.github/workflows) use GitHub-hosted Ubuntu
24.04 runners. Each workflow also supports manual dispatch. For the
commands and local prerequisites, see [Local validation](LOCAL_VALIDATION.md).

| Workflow | Coverage |
| --- | --- |
| [Rust MCU workspace](../../.github/workflows/rust.yml) | Formatting, Clippy, host tests, Arm build and size, slot packaging, fault vectors, bootloader model and dependency checks |
| [Renode simulation](../../.github/workflows/renode.yml) | Board-level tests and selected runs of the mutation suite |
| [Stock bootloader emulation](../../.github/workflows/stockboot.yml) | Python model tests and Unicorn harness for boot and update logic |

## Workspace and bootloader

The Rust workflow runs on pull requests and pushes to `main`. The two
supply chain tools are `cargo-deny` and `cargo-audit`. The firmware job
builds the controller with the pinned Arm toolchain, checks its size,
packs a slot image and exercises it in the bootloader harness.

`cargo xtask faults` checks the startup and interrupt tables and the
fault handler in the default and fan-brake variants. The simulation
features `sim-*` and `mutant-*` require `sim`. A hardware build with
a simulation variant fails at compile time.

The [bootloader tests](../../sim/stock-bootloader/README.md) include
cases that require a privately supplied stock image. Those cases skip
in public CI. The stand-ins are written for simulation and exercise
the same update protocol. A passing model test alone does not establish
how a particular unit behaves. See [Boot attempts](BOOT_ATTEMPT.md) and
[Bootloader handoff](HANDOFF.md) for what the harness observes.

## Renode simulation

The regular suite runs on pushes to `main` and when a pull request changes
the firmware, simulation inputs or workflow. The `final-validation` label
and manual dispatch also select the mutation tests. The regular job
and each of the four mutation jobs have a six-hour limit. These jobs
run independently. Each mutation job checks the baselines and requires
the selected change to cause a failure in its assigned test.

Use `cargo xtask sim-mutants` in `mcu/` for the whole suite, or
`cargo xtask sim-mutants --only <name>` for one variant. See the
[Renode guide](../../sim/renode/README.md) for the suites and reports.
The workflow pins the Renode archive digest and the version of
`defmt-print`. The Python requirements under `sim/` include hashes.

## ESP32 and STM32 together

The companion [Xiaomi-ESP32-Matter](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter)
repository pins the STM32 checkout in `mcu-revision.txt`. Its
[host sender](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter/blob/main/.github/workflows/e2e-sim.yml)
and [esp-emu](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter/blob/main/.github/workflows/e2e-emu.yml)
workflows exercise a transfer across both processors. The esp-emu job
uses the real ESP32 application with test keys, a virtual clock and the
Renode board model. The adapter passes the serial traffic in both
directions. See the [scenario list and limits](END_TO_END_SIMULATION.md#8-the-real-esp32-image-in-esp-emu-joined-to-the-simulated-mcu).
