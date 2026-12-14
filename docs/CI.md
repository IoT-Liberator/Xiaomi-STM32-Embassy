# Continuous integration

The [workflows](../.github/workflows/) run on Ubuntu 24.04. Each also
supports manual dispatch. For developer commands and dependencies, see
[local validation](LOCAL_VALIDATION.md).

| Workflow | Automatic triggers | Coverage |
| --- | --- | --- |
| [Rust MCU workspace](../.github/workflows/rust.yml) | Pull requests and pushes to `main` | Format, Clippy, host tests, 3H Arm release build, size, packaging, vectors, boot harness, dependency policies and advisories |
| [Stock bootloader emulation](../.github/workflows/stockboot.yml) | Changes to the harness or workflow in a PR or a push to `main`, plus changes to [the bootloader reference](STOCK_BOOTLOADER.md) in a PR | Python and Unicorn model tests with private capture lookup disabled |
| [Renode simulation](../.github/workflows/renode.yml) | Pushes to `main` and eligible PRs | 3H firmware suites, with separate mutation jobs for selected runs |

## Renode coverage

The [Renode branch filter](../.github/workflows/renode.yml) excludes PRs
targeting the purifier integration branch. Run Renode locally for that branch. On other PRs,
the workflow considers non-Markdown changes under `mcu/` and `sim/`
and changes to the Renode workflow itself. Manual dispatch and the
`final-validation` label on an eligible PR select both the regular suite
and four mutation shards. Each job has a six-hour limit.

The default CI invocation of `cargo xtask sim` selects 3H. The four
other products have host coverage in the Rust workflow. Their [board
suites](../sim/renode/README.md) require explicit local invocations such
as `cargo xtask sim --board za1`.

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
