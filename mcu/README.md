# MCU Rust workspace

[Board selectors and output paths](../docs/BUILD_TARGETS.md) ·
[Hardware and drivers](../docs/README.md) · [Local validation](../docs/LOCAL_VALIDATION.md)

Run these commands from `mcu/`. The [toolchain file](rust-toolchain.toml)
selects the compiler and Arm target. Install [flip-link](../README.md#build-a-controller)
once for linked builds. Use `XTASK_LOCKED=1` or `--locked` to use the
existing Cargo lockfile, and `XTASK_OFFLINE=1` or `--offline` for offline Cargo operations.

## Workspace layout

| Directory | Role |
| --- | --- |
| [crates/](crates/) | Host-testable control, serial protocol, sensors, display, settings and image codecs |
| [boards/](boards/) | Clocks, pins, peripheral initialization, interrupt routing and memory maps |
| [apps/app-3h/](apps/app-3h/) | 3H hardware and simulator entry points |
| [apps/app-purifier/](apps/app-purifier/) | One simulator application for Elite, 4, 4 Pro and Smartmi |
| [xtask/](xtask/) | Board selection, build, size, packaging and local simulation |

`cargo xtask test` runs host tests across the five profiles. `cargo xtask fmt --check`
checks formatting. `cargo xtask lint` covers the host workspace and 3H
variants. Use `cargo xtask lint --board <selector>` for each other Arm target.

## Selecting a board

The default is `mb3`. Build one board per Cargo invocation. Each selector
links a separate binary with its own [clock and pin assignments](../docs/PURIFIER_PROFILES.md).
The [MIIO link](../docs/LINK_SERVICE.md) is shared. [Extensions](../docs/MIIO_EXTENSIONS.md#applicability)
depend on the model, sensor and negotiated capabilities.

### Elite, 4, 4 Pro and Smartmi

The four [simulator ports](boards/purifier-ports/PORTS.md) use TIM5 for
Embassy time. They always select simulation, even without `--sim`.
Run the following locally. The [simulation](../docs/LOCAL_VALIDATION.md#simulation)
needs nothing beyond the Rust toolchain.

```sh
export XTASK_LOCKED=1
for board in meb1 mb5 vb4 za1
do
    cargo xtask lint --board "$board"
    cargo xtask build --board "$board" --release
    cargo xtask size --board "$board"
    cargo xtask pack --board "$board"
    cargo xtask verify --board "$board" "target/pack/$board.sim.bin"
    cargo xtask sim --board "$board"
done
```

`check-board` checks pin traits. The linked builds also check vector and
memory placement. A valid [emulator transfer](../docs/IMAGE_FORMAT.md)
is not suitable for installation on hardware.

### 3H

The 3H uses TIM2 for Embassy time and TIM5 channel 2 for the fan clock.

```sh
export XTASK_LOCKED=1
cargo xtask build --release
cargo xtask size
cargo xtask pack
cargo xtask verify target/pack/app-3h.slot.bin
cargo xtask faults
```

The application budget is 200 KiB. [The flash map](boards/board-3h/memory.x)
and [bootloader reference](../docs/STOCK_BOOTLOADER.md) distinguish the
208 KiB primary slot from staging and the boot flag. The 3H retains its
original bootloader. **Never install `boot-3h` or an ELF.** No hardware
runner is selected by default.

| Feature | Use |
| --- | --- |
| `rtt` | Default 3H RTT logging |
| `sim` | Simulation, synthetic parameters and USART2 logs. Mutually exclusive with `rtt`. |
| `sim-params-unknown` | Simulation test of stopped behavior when motor parameters are unavailable |
| `sim-curve-forced` | Activate [AutoCurve](../docs/AUTO_CURVE.md) in a simulation with synthetic EEPROM values |
| `fan-brake` | Optional PC2 policy. Unknown brake polarity inhibits hardware operation. |

The [scenario guide](../sim/cortexsim/README.md) describes the default suites
and mutation tests. The [EEPROM tests](../docs/EEPROM_LAYOUT.md) that
need a local capture use `AP3H_EVIDENCE_DIR` and skip those comparisons
when no fixture is available.
