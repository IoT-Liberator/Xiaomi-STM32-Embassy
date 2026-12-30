# MCU Rust workspace

[Follow a reading, motor command or firmware update through the source](../docs/SOURCE_MAP.md)

[Board selectors and output paths](../docs/BUILD_TARGETS.md) ·
[Hardware and drivers](../docs/README.md) · [Local validation](../docs/LOCAL_VALIDATION.md)

Run these commands from `mcu/`. The [toolchain file](rust-toolchain.toml)
selects the compiler and both Arm targets. Install [flip-link](../README.md#build-a-controller)
once for linked builds. Use `XTASK_LOCKED=1` or `--locked` to use the
existing Cargo lockfile, and `XTASK_OFFLINE=1` or `--offline` for offline Cargo operations.

## Workspace layout

| Directory | Role |
| --- | --- |
| [crates/](crates/) | Host-testable control, serial protocol, sensors, display, settings and image codecs |
| [boards/](boards/) | Clocks, pins, peripheral initialization, interrupt routing and memory maps |
| [apps/purifier/](apps/purifier/) | Seven purifier models across eight board profiles |
| [apps/humidifier/](apps/humidifier/) | [Humidifier guide](../docs/HUMIDIFIER.md) · CA4 automatic and manual control |
| [apps/fan/](apps/fan/) | [Fan guide](../docs/FAN.md) · ZA3, ZA4 and ZA5 wind, panel and restart behavior |
| [xtask/](xtask/) | Board selection, build, size, packaging and local simulation |

`cargo xtask test` runs the host workspace tests. `cargo xtask fmt --check`
checks formatting. [`cargo xtask lint`](xtask/src/main.rs) covers the host
workspace and [all eight purifier profiles](xtask/src/board.rs).

The [Smartmi fan and humidifier profiles](../docs/SMARTMI_BOARDS.md) run
in [simulation](../sim/cortexsim/firmware/fan_humidifier/README.md) only.

An OLED selector names a purifier. Products sharing a hardware design reuse its
[pin map](boards/purifier-boards/src/board/). The [model registry](crates/purifier-models/src/lib.rs)
lists the firmware, packed-image tests and factory UART checks for another
OLED product that shares a board. Each new comparison needs a reference pin
and [independent expectations](../sim/comparison/purifiers/profiles.rs).
The application feature selects the product and enables its physical board.
[build.rs](apps/purifier/build.rs) derives the hardware configuration for tasks,
while [model.rs](apps/purifier/src/model.rs) supplies the product capabilities.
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
The [product definition](crates/purifier-models/src/lib.rs) lists the integration
points. The [output profile](apps/purifier/src/model.rs) describes the product outputs.

The humidifier and standalone fan libraries have their own settings and
[board observations](boards/stm32f0-wiring/src/lib.rs). The
[Smartmi link](crates/smartmi-link/src/session.rs) chooses the announcement
order and dialect. It shares [framing, acknowledgements and numeric transactions](crates/miot-session/src/lib.rs)
with the segment display controllers. The [fan and humidifier simulator](../sim/cortexsim/firmware/fan_humidifier/README.md)
runs the fans and humidifier from a simulated
reset with a host-supplied vector table. All four start off and have no actuator
outputs. These models are absent from the slot-image and build selectors.
The inspected applications have Cortex-M0 code, a nominal 48 MHz clock and
vector base `0x08002000`. The exact silicon and loader are unconfirmed.

To run the application and UART fixtures, or check the libraries against the
generic Cortex-M0 compiler target, run the following commands.

```sh
cargo test --locked -p humidifier -p humidifier-boards -p fan -p fan-boards -p smartmi-link -p miot-session
cargo check --locked --target thumbv6m-none-eabi \
    -p humidifier -p humidifier-boards -p fan -p fan-boards -p smartmi-link -p miot-session
```

The [purifier application](apps/purifier/src/lib.rs) uses a common
[control cycle](crates/purifier-runtime/src/cycle.rs) and
[motor supervisor](crates/purifier-core/src/motor.rs) across seven models.
The [3C and 4 Lite application state](apps/purifier/src/numeric.rs) supports
the [segment keys](apps/purifier/src/segment_keys.rs),
[digit rendering](apps/purifier/src/segment_display.rs) and
[numeric radio properties](apps/purifier/src/miio/numeric/mod.rs).

## Segment scheduling

The [STM32F0 loop](apps/purifier/src/runtime/segments/mod.rs) samples the
contact, particles and rising tachometer edges before handling key releases.
It feeds the [deadline and watchdog](apps/purifier/src/runtime/segments/boot.rs)
only after completing a pass. The [polling adapter](apps/purifier/src/polling/mod.rs)
keeps the [particle driver](apps/purifier/src/polling/particles.rs), control
cycle and three external source slots outside the state copied for numeric
radio transactions.
The [radio](apps/purifier/src/runtime/segments/radio.rs) receives into a
32-byte DMA ring. The [settings adapter](apps/purifier/src/runtime/segments/settings.rs)
advances one transfer step at a time and verifies each write.

Run `cargo xtask sim --board mb4` to exercise the [packed application](../sim/cortexsim/firmware/segmented/README.md).
Repeat with `mb4a` and `rmb1`.
These three profiles are simulation targets. They cannot accept MCU updates.

## OLED scheduling

The [entry point](apps/purifier/src/main.rs) binds the selected peripherals.
The [motor task](apps/purifier/src/motor/mod.rs) runs on an interrupt executor.
It arms the independent timer once, then feeds it at the end of each
completed motor pass. A thread-mode
[health task](apps/purifier/src/health.rs) feeds the watchdog after observing
progress on the motor executor. The task qualifies startup after six
consecutive 500 ms intervals with supervisor progress. The radio can remain
silent throughout startup and local operation. See [deadlines](../docs/SUPERVISOR_DEADLINE.md)
and the [startup scenarios](../sim/cortexsim/tests/startup.rs).

The controller consumes timestamped particle readings and publishes display
updates. A [panel service](crates/ui/PANEL.md) handles timestamped key input and
presentation in the control task on every OLED board. The display task owns
the SPI DMA transfer. The [climate task](apps/purifier/src/sensors/climate.rs)
shares its [bus](apps/purifier/src/runtime/shared_bus.rs) with the other devices on it, one transfer
at a time. The 3H binding supplies its loader handoff and calibrated speeds.

## Selecting an OLED build

The board selects the optimized build. The simulator runs its unsigned
[packed file](../docs/IMAGE_FORMAT.md#signed-files) and uses the matching
ELF for symbols. The [3H smoke tests](../sim/cortexsim/tests/smoke.rs)
also read the RTT log in RAM. Simulation needs no firmware feature or
separate build.

Commands for a single image require `--board <selector>`. Each selector
links a separate binary with its own [clock and pin assignments](../docs/PURIFIER_PROFILES.md).
The [MIIO link](../docs/LINK_SERVICE.md) is shared. [Extensions](../docs/MIIO_EXTENSIONS.md#applicability)
depend on the model, sensor and negotiated capabilities.

### Build and simulate an OLED board

The [board bindings](boards/purifier-boards/PORTS.md) select TIM2 for
Embassy time on 3H and TIM5 on the other boards. The 3H drives its fan
from TIM5 channel 2. Run the [same commands](../docs/LOCAL_VALIDATION.md#simulation)
for each board. The transfer filename follows the loader format.

```sh
export XTASK_LOCKED=1
for board in mb3 meb1 mb5 vb4 za1
do
    cargo xtask build --board "$board"
    cargo xtask size --board "$board"
    cargo xtask faults --board "$board"
    cargo xtask pack --board "$board"
    cargo xtask verify --board "$board" "target/pack/$board.bin"
    cargo xtask sim --board "$board"
done
```

`check-board` checks pin traits. The linked builds also check vector and
memory placement. A valid [transfer](../docs/IMAGE_FORMAT.md) does not say that
the image was [tried on a unit](../docs/UNITS.md).

The 3H application budget is 200 KiB. [The flash map](boards/purifier-boards/memory.x)
and [bootloader reference](../docs/STOCK_BOOTLOADER.md) distinguish the
208 KiB primary slot from staging and the boot flag. The 3H retains its
original bootloader. **Never install an ELF.**

The [scenario guide](../sim/cortexsim/README.md) describes the suites
and the deliberate defects they must notice. The separate [original
firmware tests](../sim/stock-bootloader/README.md) cover startup on all
eight profiles and loader recovery on 3H. The [EEPROM tests](../docs/EEPROM_LAYOUT.md) that
need a local capture use `AP3H_EEPROM_IMAGE` and skip those comparisons
when no fixture is available.
