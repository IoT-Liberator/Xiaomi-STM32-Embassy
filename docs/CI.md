# Continuous integration

The [workflows](../.github/workflows/) run on Ubuntu 24.04. Each also
supports manual dispatch. For developer commands and dependencies, see
[local validation](LOCAL_VALIDATION.md).

| Workflow | Automatic triggers | Coverage |
| --- | --- | --- |
| [Rust MCU workspace](../.github/workflows/rust.yml) | Pull requests and pushes to `main` | Format, Clippy, host tests, 3H Arm release build, size, packaging, vectors, boot harness, dependency policies and advisories |
| [Stock bootloader emulation](../.github/workflows/stockboot.yml) | Changes to the harness or workflow in a PR or a push to `main`, plus changes to [the bootloader reference](STOCK_BOOTLOADER.md) in a PR | Python and Unicorn model tests with private capture lookup disabled |
| [Renode simulation](../.github/workflows/renode.yml) | Pushes to `main` and eligible PRs | 3H firmware suites, signed simulator transfers for the four other models and separate mutation jobs for selected runs |

## Renode coverage

The [Renode workflow](../.github/workflows/renode.yml) runs both regular
jobs on every push to `main`. On pull requests to any branch, it checks
the full PR diff for changes to non-Markdown files under `mcu/` or `sim/`,
the transfer scripts under `tools/` or the workflow itself.
Manual dispatch and adding the `final-validation` label to a PR also run
four mutation shards. Each job has a six-hour limit.

The `sim` job runs `cargo xtask sim` for 3H. The `products` job
builds Elite, 4, 4 Pro and Smartmi, signs their simulator manifests with
a temporary test key and boots each verified payload in its [board
suite](../sim/renode/README.md). See [signed simulator transfers](IMAGE_FORMAT.md#signed-simulator-transfers)
for the local commands. Host tests exercise the Matter simulator envelope
with synthetic containers. CI stores test reports and uses no release key.

## Scope of the results

The [bootloader harness](../sim/stock-bootloader/README.md) skips private
capture cases when the bundle is absent. The [stand-ins](../sim/standin/README.md)
supply synthetic firmware for separate integration tests. A passing CI
run does not imply a hardware test or a run of every model.

The [ESP32 companion](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter)
owns the [host sender](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter/blob/main/.github/workflows/e2e-sim.yml)
and [esp-emu](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter/blob/main/.github/workflows/e2e-emu.yml)
workflows. They use the companion's [pinned MCU revision](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter/blob/main/mcu-revision.txt).
See [two-processor coverage](END_TO_END_SIMULATION.md).
