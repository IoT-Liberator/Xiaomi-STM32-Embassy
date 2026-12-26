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
| [apps/purifier/](apps/purifier/) | One application for 3H, Elite, 4, 4 Pro and Smartmi |
| [xtask/](xtask/) | Board selection, build, size, packaging and local simulation |

`cargo xtask test` runs host tests across the five profiles. `cargo xtask fmt --check`
checks formatting. `cargo xtask lint` covers the host workspace and all five boards.

A selector names a product. Products sharing a hardware design reuse its
[pin map](boards/purifier-boards/src/board/). The [model registry](crates/slot-image/src/product.rs)
lists four firmware edits and three regression edits for a compatible model.
The application feature selects the product and enables its physical board.
[build.rs](apps/purifier/build.rs) derives the hardware configuration for tasks,
while [model.rs](apps/purifier/src/model.rs) keeps the product identity.
[Initialization](boards/purifier-boards/src/init.rs) binds those pins to
[drivers](boards/purifier-boards/src/drivers/) and hands the
[resources](boards/purifier-boards/src/resources/mod.rs) to the application.
For the clock source and timer frequencies see [clocks](boards/purifier-boards/src/clocks/).
The [boot modules](boards/purifier-boards/src/boot/) cover reset state,
image layout and loader handoff.

## Application boundaries

Use one application per appliance family. A purifier with or without a panel
belongs in `apps/purifier`. All current targets use a panel. A first headless
target will need to omit panel resources, input handling and display tasks at
build time while retaining the control loop and motor supervision.
The [product definition](crates/slot-image/src/product.rs) lists the integration
points and the [output profile](apps/purifier/src/model.rs) selects policies.

Reserve `apps/humidifier` and `apps/fan` for their own control loops when
those families are implemented. The fan driver under `purifier-boards`
drives a purifier motor. A standalone fan is a separate appliance. Share
peripheral drivers and protocol codecs where the hardware and dialect match.

## Scheduling

The [entry point](apps/purifier/src/main.rs) binds the selected peripherals.
The [motor task](apps/purifier/src/motor.rs) runs on an interrupt executor.
Only a completed motor pass feeds the independent timer. A thread-mode
[health task](apps/purifier/src/health.rs) feeds the watchdog after observing
progress on the motor executor. See [deadlines](../docs/SUPERVISOR_DEADLINE.md).

The controller consumes timestamped particle readings and publishes display
updates. The display task owns the SPI DMA transfer. On 4 and 4 Pro one bus
owner serializes EEPROM, filter and climate transactions. The 3H binding
handles its loader handoff, calibrated speeds and separate touch bus.

## Selecting a board

The board is the only choice. There is one build of each: the optimized image
that ships, with its log in RAM (RTT). The simulator runs its packed file. No
code asks whether it is simulated, and no feature changes what an image does.

The default is `mb3`. Each selector
links a separate binary with its own [clock and pin assignments](../docs/PURIFIER_PROFILES.md).
The [MIIO link](../docs/LINK_SERVICE.md) is shared. [Extensions](../docs/MIIO_EXTENSIONS.md#applicability)
depend on the model, sensor and negotiated capabilities.

### Elite, 4, 4 Pro and Smartmi

The four [board bindings](boards/purifier-boards/PORTS.md) use TIM5 for
Embassy time.
Run the following locally. The [simulation](../docs/LOCAL_VALIDATION.md#simulation)
needs nothing beyond the Rust toolchain.

```sh
export XTASK_LOCKED=1
for board in meb1 mb5 vb4 za1
do
    cargo xtask build --board "$board"
    cargo xtask size --board "$board"
    cargo xtask pack --board "$board"
    cargo xtask verify --board "$board" "target/pack/$board.bin"
    cargo xtask sim --board "$board"
done
```

`check-board` checks pin traits. The linked builds also check vector and
memory placement. A valid [transfer](../docs/IMAGE_FORMAT.md) does not say that
the image was [tried on a unit](../docs/UNITS.md).

### 3H

The 3H uses TIM2 for Embassy time and TIM5 channel 2 for the fan clock.

```sh
export XTASK_LOCKED=1
cargo xtask build
cargo xtask size
cargo xtask pack
cargo xtask verify target/pack/app-3h.slot.bin
cargo xtask faults
```

The application budget is 200 KiB. [The flash map](boards/purifier-boards/memory.x)
and [bootloader reference](../docs/STOCK_BOOTLOADER.md) distinguish the
208 KiB primary slot from staging and the boot flag. The 3H retains its
original bootloader. **Never install an ELF.**

The [scenario guide](../sim/cortexsim/README.md) describes the suites
and the deliberate defects they must notice. The [EEPROM tests](../docs/EEPROM_LAYOUT.md) that
need a local capture use `AP3H_EVIDENCE_DIR` and skip those comparisons
when no fixture is available.
