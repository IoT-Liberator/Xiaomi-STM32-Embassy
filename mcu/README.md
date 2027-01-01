# MCU Rust workspace

[Follow a reading, motor command or firmware update through the source](../docs/development/source-map.md)

[Product selectors and output paths](../docs/development/build-targets.md) ·
[Hardware and drivers](../docs/README.md) · [Local validation](../docs/validation/README.md)

Run these commands from `mcu/`. The [toolchain file](rust-toolchain.toml)
selects the compiler and both Arm targets. Install [flip-link](../README.md#build-a-controller)
once for linked builds. Use `XTASK_LOCKED=1` or `--locked` to use the
existing Cargo lockfile, and `XTASK_OFFLINE=1` or `--offline` for offline Cargo operations.

## Workspace layout

| Directory | Role |
| --- | --- |
| [crates/](crates/) | Host-testable control, serial protocol, sensors, display, settings and image codecs |
| [products/](products/) | Product identity, application configuration, radio dialect, calibrations and loader selection |
| [boards/](boards/) | Electrical topology, oscillators, pins, peripheral initialization and interrupt routing |
| [loaders/](loaders/) | Native image formats, application locations and transfer contracts |
| [processors/](processors/) | Core, memory banks, clock constraints and vector relocation |
| [apps/purifier/](apps/purifier/) | Seven purifier models across eight board profiles |
| [apps/humidifier/](apps/humidifier/) | [Humidifier guide](../docs/apps/humidifier/README.md) · CA4 automatic and manual control |
| [apps/fan/](apps/fan/) | [Fan guide](../docs/apps/fan/README.md) · ZA3, ZA4 and ZA5 wind, panel and restart behavior |
| [xtask/](xtask/) | Board selection, build, size, packaging and local simulation |

`cargo xtask test` runs the host workspace tests. `cargo xtask fmt --check`
checks formatting. [`cargo xtask lint`](xtask/src/main.rs) covers the host
workspace and [all eight purifier profiles](xtask/src/board.rs).

The [Smartmi fan and humidifier profiles](../docs/boards/smartmi.md) run
in [simulation](../sim/cortexsim/firmware/fan_humidifier/README.md) only.

Inspect a product without a device or a cross build. For example, run
`cargo xtask inspect --product mb3` and follow the [declaration](products/purifier/mb3/mod.rs)
to the [board](boards/purifier/ac_m6_b01.rs) and [processor](processors/stm32f412/mod.rs).
The [Elite board](boards/purifier/meb1_board.rs) illustrates another bus
layout. Each board declaration groups the controller, pins and attached
devices in the same place.
The [product registry](products/purifier/registry.rs) and [module selection](products/purifier/selection.rs)
determine the declarations available to each build. [build.rs](apps/purifier/build.rs)
configures the application and [generates the linker layout](apps/purifier/build/linker.rs).
[Initialization](boards/purifier-boards/src/init.rs) binds those pins to
[drivers](boards/purifier-boards/src/drivers/) and hands the
[resources](boards/purifier-boards/src/resources/mod.rs) to the application.
For the clock source and timer frequencies see [clocks](boards/purifier-boards/src/clocks/).
The [boot modules](boards/purifier-boards/src/boot/) cover reset state,
image layout and loader handoff.

## Application boundaries

Use one application per appliance family. A purifier with or without a panel
belongs in `apps/purifier`. All production profiles use a panel. The
[headless trial](../sim/cortexsim/fixtures/composition/README.md) runs
the same control loop and motor supervision without a display and keeps
local key input.

[Settings restoration](apps/purifier/src/storage/settings.rs) merges untouched
preferences with early commands. [Filter accounting](apps/purifier/src/filter/mod.rs)
routes checkpoints to the tag, its optional EEPROM mirror or the
[standalone EEPROM record](apps/purifier/src/storage/sparse.rs).

The [source map](../docs/development/source-map.md#adding-a-purifier) lists the integration points. Each OLED product declares its [outputs](products/purifier/mb3/outputs.rs) beside its motor and protocol profiles. The [runtime binding](apps/purifier/src/model.rs) consumes them.

The [humidifier](products/humidifier/mod.rs) and [standing fan](products/fan/mod.rs)
declarations supply the operating limits, board and radio profile.
The [Smartmi link](crates/smartmi-link/src/session.rs) applies each
profile's announcement order and dialect. It shares [framing, acknowledgements and numeric transactions](crates/miot-session/src/lib.rs)
with the segment display controllers. The [fan and humidifier simulator](../sim/cortexsim/firmware/fan_humidifier/README.md)
runs the fans and humidifier from a simulated
reset with a host-supplied vector table. All four start off and have no actuator
outputs. For these products [`xtask build` and `xtask size`](xtask/src/recipe.rs)
operate on the simulation probe. None has an installable image contract.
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
For Service 91 GETs, [`read_extension`](apps/purifier/src/miio/numeric/service91.rs)
checks the shared access rules and encodes the requested value.

## Segment scheduling

The [STM32F0 loop](apps/purifier/src/runtime/cooperative/mod.rs) samples the
contact, particles and rising tachometer edges before handling key releases.
It feeds the [deadline and watchdog](apps/purifier/src/runtime/cooperative/boot.rs)
only after completing a pass. The [polling adapter](apps/purifier/src/polling/mod.rs)
keeps the [particle driver](apps/purifier/src/polling/particles.rs), control
cycle and three external source slots outside the state copied for numeric
radio transactions.
The [radio](apps/purifier/src/runtime/cooperative/radio.rs) receives into a
32-byte DMA ring. The [settings adapter](apps/purifier/src/runtime/cooperative/settings.rs)
advances one transfer step at a time and verifies each write.

Run `cargo xtask sim --board mb4` to exercise the [packed application](../sim/cortexsim/firmware/segmented/README.md).
Repeat with `mb4a` and `rmb1`.
These three profiles are simulation targets. They cannot accept MCU updates.

## OLED scheduling

The [entry point](apps/purifier/src/main.rs) binds the selected peripherals.
The [motor task](apps/purifier/src/motor/interrupt.rs) runs on an interrupt executor.
It arms the independent timer once, then feeds it at the end of each
completed motor pass. A thread-mode
[health task](apps/purifier/src/health.rs) feeds the watchdog after observing
progress on the motor executor. The task qualifies startup after six
consecutive 500 ms intervals with supervisor progress. The radio can remain
silent throughout startup and local operation. See [deadlines](../docs/apps/purifier/motor-deadlines.md)
and the [startup scenarios](../sim/cortexsim/tests/startup.rs).

The controller consumes timestamped particle readings and publishes display
updates. A [panel service](crates/ui/PANEL.md) handles timestamped key input and
presentation in the control task on every OLED board. The display task owns
the SPI DMA transfer. The [climate task](apps/purifier/src/sensors/climate.rs)
shares its [bus](apps/purifier/src/runtime/shared_bus.rs) with the other devices on it, one transfer
at a time. The 3H binding supplies its loader handoff and calibrated speeds.

## Selecting an OLED build

The product selector chooses the optimized build. The simulator runs its unsigned
[packed file](../docs/firmware/image-formats.md#native-files) and uses the matching
ELF for symbols. The [3H smoke tests](../sim/cortexsim/tests/smoke.rs)
also read the RTT log in RAM. Simulation needs no firmware feature or
separate build.

Select one image with `--product <selector>` or its equivalent
`--board <selector>`. Each product links a separate binary with its own
[clock and pin assignments](../docs/apps/purifier/README.md).
The [MIIO link](../docs/protocols/miio/README.md) is shared. [Extensions](../docs/protocols/service-91/README.md#applicability)
depend on the model, sensor and negotiated capabilities.

### Build and simulate an OLED board

The [board bindings](boards/purifier-boards/PORTS.md) select TIM2 for
Embassy time on 3H and TIM5 on the other boards. The 3H drives its fan
from TIM5 channel 2. Run the [same commands](../docs/validation/README.md#simulation)
for each board. The default native filename uses the product selector,
for example `mb3.bin`.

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

`check-board` type-checks the selected application and its peripheral
bindings. The linked builds also check vector and memory placement. A valid [transfer](../docs/firmware/image-formats.md) does not say that
the image was [tried on a unit](../docs/validation/units.md).

The [native slot application budget](xtask/src/purifier.rs) is 200 KiB. [The resolved flash map](products/purifier/memory.rs)
and [bootloader reference](../docs/firmware/bootloaders.md) distinguish the
208 KiB primary slot from staging and the boot flag. The 3H retains its
original bootloader. **Never install an ELF.**

The [scenario guide](../sim/cortexsim/README.md) describes the suites
and the deliberate defects they must notice. The separate [original
firmware tests](../sim/stock-bootloader/README.md) cover startup on all
eight profiles and loader recovery on 3H. The [EEPROM tests](../docs/apps/purifier/eeprom-layout.md) that
need a local capture use `AP3H_EEPROM_IMAGE` and skip those comparisons
when no fixture is available.
