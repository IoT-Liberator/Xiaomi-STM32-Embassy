# Xiaomi-STM32-Embassy

Three Rust applications cover seven air purifiers, three Smartmi standing
fans and one Smartmi evaporative humidifier. The Wi-Fi processor talks to
the controller over UART. Start with the appliance and its radio model ID.

| Application | Models | What you can run |
| --- | --- | --- |
| [Air purifier](mcu/apps/purifier/) | 3H, Elite, 4, 4 Pro, Smartmi ZA1, 3C and 4 Lite | [Five OLED builds](#oled-boards) and [3C and 4 Lite builds](sim/cortexsim/firmware/segmented/README.md) |
| [Fan](docs/FAN.md) | Standing Fan 2 (ZA3), Standing Fan 2S (ZA4) and Standing Fan 3 (ZA5) | [Host controls](mcu/apps/fan/) and [CortexSim scenarios](sim/cortexsim/tests/fan_humidifier/fan.rs) |
| [Humidifier](docs/HUMIDIFIER.md) | Evaporative Humidifier 2 (CA4) | [Host controls](mcu/apps/humidifier/) and [CortexSim scenarios](sim/cortexsim/tests/fan_humidifier/ca4.rs) |

[Purifier OLED gallery](docs/UI_GALLERY.md) · [Smartmi control panels](docs/SMARTMI_BOARDS.md#control-panels) · [Local tests](docs/LOCAL_VALIDATION.md) · [Documentation](docs/README.md)

## Smartmi fans and humidifier

| Radio model | MCU versions | UART properties | Board profile |
| --- | --- | --- | --- |
| `zhimi.fan.za3` | `0013` | Named MiIO | [ZA3](mcu/boards/fan-boards/src/lib.rs#L110) |
| `zhimi.fan.za4` | `0013`, `0014` | Named MiIO | [ZA4](mcu/boards/fan-boards/src/lib.rs#L124) |
| `zhimi.fan.za5` | `0018`, `0024` | Numeric MIoT | [ZA5](mcu/boards/fan-boards/src/lib.rs#L138) |
| `zhimi.humidifier.ca4` | `0017` | Numeric MIoT | [CA4](mcu/boards/humidifier-boards/) |

The fans have status LEDs. The humidifier shows relative humidity during
use and water level while filling. The [panel evidence](docs/SMARTMI_BOARDS.md#control-panels)
points to fixed segments and indicators. No OLED is confirmed on these four models.

The two applications run as libraries on the host and in a
[CortexSim probe](sim/cortexsim/firmware/fan_humidifier/README.md). Neither has a motor driver,
installation image or update path.

[Run the Smartmi tests](docs/LOCAL_VALIDATION.md#smartmi-fans-and-humidifier) ·
[Compare with original firmware](sim/comparison/smartmi/README.md)

## Air purifiers

All eight board profiles build one [purifier application](mcu/apps/purifier/src/main.rs).
From `mcu/`, run `cargo xtask build --board mb3` for the 3H or use any selector below.
The five OLED profiles launch Embassy tasks in
[`runtime/ports.rs`](mcu/apps/purifier/src/runtime/ports.rs).
The STM32F0 profiles have 8 KiB of SRAM. They use a [polling loop](mcu/apps/purifier/src/runtime/segments/mod.rs)
with the same [controller](mcu/crates/purifier-core/src/controller.rs), motor supervisor,
particle decoder and [speed profiles](mcu/crates/profiles/src/).
[Reference comparisons](sim/comparison/README.md) cover eight board profiles across seven purifiers.
The MCU reads sensors, controls the fan, drives the display and handles local input. A separate
Wi-Fi processor communicates with the MCU over MIIO UART.

[Runs on real units](docs/UNITS.md) identifies the 3H and 4 Pro builds
installed on hardware. Elite, 4, Smartmi ZA1, 3C and 4 Lite have run only in simulation.
Releases require signed copies of applications that ran on a unit.
Signing changes the 3H slot header. See the [glossary](docs/README.md#glossary)
for controller, protocol and update terms.

[What each model can do](sim/cortexsim/tests/functions/model_expectations.md)
is also the source of the [per-model regression checks](docs/FUNCTIONS.md).

| Xiaomi 3H · Auto | Rust · Auto | ESP32 update | Factory reset | Pairing demo |
| :---: | :---: | :---: | :---: | :---: |
| ![Xiaomi 3H showing PM2.5 of 12](docs/images/3h/xiaomi/auto-12.png) | ![Rust showing the same reading](sim/golden/ui/main_pm12.png) | ![Update at 42 percent](sim/golden/ui/update.png) | ![Two-key hold and factory reset countdown](docs/images/3h/factory-reset.gif) | ![Illustrative QR with an all-zero manual code](sim/golden/ui/qr_pairing.png) |

[**Open the OLED gallery**](docs/UI_GALLERY.md) for the original screens
of all five models, the Rust bar with different particle sensors, animated
button holds and examples of the pairing and update screens.
The example QR contains `0000-000-0000` and cannot commission a device.

## OLED boards

| Purifier | MIIO model | Selector | CPU clock | OLED | Pin map |
| --- | --- | --- | ---: | --- | --- |
| 3H | `zhimi.airpurifier.mb3` | `mb3` (default) | 56 MHz | SSD1327 | [AC-M6-B01](docs/PINMAP_MB3.md) |
| Elite | `zhimi.airp.meb1` | `meb1` | 72 MHz | SSD1327 | [Elite](docs/PINMAP_MEB1.md) |
| 4 | `zhimi.airp.mb5` | `mb5` | 72 MHz | SSD1327 | [4](docs/PINMAP_MB5.md) |
| 4 Pro | `zhimi.airp.vb4` | `vb4` | 72 MHz | SSD1327 | [4 Pro](docs/PINMAP_VB4.md) |
| Smartmi | `zhimi.airpurifier.za1` | `za1` | 120 MHz | SSD1320 | [Smartmi](docs/PINMAP_ZA1.md) |

The pin maps distinguish inferred assignments from those checked on
hardware. The [board comparison](docs/PURIFIER_PROFILES.md) lists the parts
of each board. To follow the implementation, open the file named after the
selector in [board/](mcu/boards/purifier-boards/src/board/), then choose the
peripheral in [drivers/](mcu/boards/purifier-boards/src/drivers/).

## Segment display boards

| Purifier | MIoT model | Simulation profile | Radio UART TX / RX | Pin map |
| --- | --- | --- | --- | --- |
| 3C | `zhimi.airpurifier.mb4` | `mb4` | USART1 PB6 / PB7 | [mb4](docs/PINMAP_MB4.md) |
| 3C | `zhimi.airp.mb4a` | `mb4a` | USART1 PB6 / PB7 | [mb4a](docs/PINMAP_MB4A.md) |
| 4 Lite | `zhimi.airp.rmb1` | `rmb1` | USART2 PA2 / PA3 | [rmb1](docs/PINMAP_RMB1.md) |

Run `cargo xtask sim --board mb4` from `mcu/` to build the complete unsigned
[transfer](docs/IMAGE_FORMAT.md) and boot its application in [CortexSim](sim/cortexsim/firmware/segmented/README.md).
The [packer](mcu/xtask/src/product.rs) checks the board identity, vectors and limits.
The [reset entry](mcu/apps/purifier/src/runtime/segments/boot.rs) routes exceptions through
SRAM on the 48 MHz Cortex-M0. The [linker map](mcu/apps/purifier/segments.x)
leaves the first 8 KiB of flash outside the application. The original loader is unknown,
so these boards refuse MCU update commands. The [scenarios](sim/cortexsim/tests/segmented.rs)
exercise normal operation and settings recovery. [Deadline and restart tests](sim/cortexsim/tests/segmented/protection.rs)
exercise motor protection. The [shared defect runner](mcu/xtask/src/defects.rs)
checks that deliberately broken builds fail for the expected reason.

The [profile comparison](docs/PURIFIER_PROFILES.md#segment-display-controllers)
lists the keys, filter records and service 91 features for each revision.
All three accept up to three external sensors for Auto. The digits continue
to show local readings. These images are for simulation only.

The [fan and humidifier firmware](sim/cortexsim/firmware/fan_humidifier/README.md)
shares the [STM32F030 clock, GPIO and UART](mcu/boards/stm32f0-wiring/peripherals/)
with the segment display runtime. Each appliance family has its own
[application](mcu/apps/) and [pin maps](mcu/boards/).

## Reading the firmware

| Start with | What it connects |
| --- | --- |
| [Standing fan](mcu/apps/fan/src/lib.rs) | [Wind and gear selection](mcu/apps/fan/src/wind.rs), [panel actions](mcu/apps/fan/src/panel.rs) and [restart preferences](mcu/apps/fan/src/settings.rs) |
| [Humidifier](mcu/apps/humidifier/src/lib.rs) | [Water, climate and demand](mcu/apps/humidifier/src/control.rs) and [numeric properties](mcu/apps/humidifier/src/properties.rs) |
| [Shared Smartmi link](mcu/crates/smartmi-link/src/lib.rs) | [Radio identities](mcu/crates/smartmi-link/src/identity.rs), [polling and events](mcu/crates/smartmi-link/src/session.rs) and [UART tests](sim/cortexsim/tests/fan_humidifier/) |
| [Purifier build command](mcu/xtask/src/main.rs) | [Cargo options](mcu/xtask/src/cargo.rs), [application feature](mcu/apps/purifier/Cargo.toml) and [linker selection](mcu/apps/purifier/build.rs) |
| [OLED application entry](mcu/apps/purifier/src/main.rs) | [Slot handoff](mcu/apps/purifier/src/boot/slot_entry.rs), [task startup](mcu/apps/purifier/src/runtime/ports.rs) and [common control loop](mcu/apps/purifier/src/runtime/control.rs) |
| [OLED board resources](mcu/boards/purifier-boards/src/resources/mod.rs) | One set of ports per OLED board, handed to tasks by [startup](mcu/apps/purifier/src/runtime/ports.rs) |
| [Appliance](mcu/apps/purifier/src/lib.rs) | `Appliance::with_segments` binds the common controller to the [segment keys](mcu/apps/purifier/src/segment_keys.rs), [display](mcu/apps/purifier/src/segment_display.rs) and [numeric MIoT endpoint](mcu/apps/purifier/src/miot/mod.rs). [Identity::respond](mcu/crates/miot-session/src/identity.rs) routes ordinary commands to the [numeric parser](mcu/crates/miot-session/src/numeric.rs). [Motor scenarios](sim/cortexsim/tests/segmented/motor.rs) include `contact_during_boot`, `contact_in_each_mode` and contact opening during radio traffic. |
| [3C and 4 Lite control loop](mcu/apps/purifier/src/runtime/segments/mod.rs) | [Polled inputs](mcu/apps/purifier/src/polled_inputs.rs) supply PM2.5. A fresh H44 index raises the Auto minimum independently of the radio. The contact and tachometer paths are under [Motor protection and settings](#motor-protection-and-settings). |

### Particle readings and Auto

[Follow a 3H sample to the TIM5 registers](mcu/apps/purifier/src/motor.rs).
The worked example shows how an RPM request becomes a period and pulse width.

The common UART decoder identifies a frame format from its header. Sensor
capabilities depend on validated data and identification. A frame's
measurement time travels with its values. Radio retention during a planned
sensor sleep cannot extend the Auto index or its display lifetime.

| Start with | What it connects |
| --- | --- |
| [Particle reception](mcu/apps/purifier/src/sensors/particles.rs) | [Buffered UART](mcu/apps/purifier/src/sensors/particles.rs) and [polling](mcu/apps/purifier/src/polled_inputs.rs) feed the [same driver](mcu/crates/drivers/pms/src/driver.rs). It owns [validation and resynchronization](mcu/crates/drivers/pms/src/lib.rs), [Cubic requests and recovery](mcu/crates/drivers/pms/src/control.rs) and the original frame timestamp. [Channel projection](mcu/crates/product-inputs/src/particles.rs) shares calibrated readings across boards. The [radio view](mcu/crates/link-service/src/host_link/property_state.rs) applies model-specific PM2.5 encodings. |
| [Local gas measurements](mcu/apps/purifier/src/sensors/gas.rs) | [IAQ validation and adaptive VOC index](mcu/crates/product-inputs/src/gas.rs) feed the [gas response and fallback estimate](mcu/crates/external-air/src/gas.rs). [Auto](mcu/crates/external-air/src/control.rs) compares local gas and particle demand even without a radio. Service 91 exposes fresh native ppb at 91:16 or a clearly separate estimate at 91:17. |
| [Cooperative Auto](docs/EXTERNAL_AIR.md) | The [OLED session](mcu/crates/link-service/src/host_link/external_air_session.rs) and [segment session](mcu/apps/purifier/src/miot/air.rs) share [source lifetimes](mcu/crates/external-air/src/lib.rs) and [demand](mcu/crates/external-air/src/control.rs). The [OLED](mcu/crates/ui/src/panel/sources.rs) can show the contributors. Physical sensor properties remain local. |
| [Particle diagnostics](docs/PARTICLE_DIAGNOSTICS.md) | The [Rust LAN client](tools/sensor/src/main.rs) reads the [monitor](mcu/crates/particle-diagnostics/src/lib.rs) over service 91. [Capture](mcu/crates/particle-diagnostics/src/capture.rs) precedes parsing. [Radio write admission](mcu/crates/link-service/src/host_link/write_service91.rs) supplies the origin for the monitor's [active-operation grant check](mcu/crates/particle-diagnostics/src/wire.rs). |
| [Sample lifetime](mcu/crates/purifier-core/src/freshness.rs) | `PM_STALE_MS` applies from the final byte. [Fresh readings](mcu/crates/purifier-runtime/src/fresh_readings.rs) and the [control cycle](mcu/crates/purifier-runtime/src/cycle.rs) handle expiry. [UART scenarios](sim/cortexsim/tests/particles.rs) exercise corruption, silence and recovery. |
| [H44 index](mcu/crates/drivers/pms/src/channels.rs) | [3H panel updates](mcu/apps/purifier/src/ui/effects.rs) and the other OLED boards share [channel selection](mcu/crates/ui/src/panel/product.rs) and the [four-segment bar](mcu/crates/ui/src/ui.rs). [Service 91](mcu/crates/miio-device/src/service91.rs) separates the numeric PM10 compatibility field (91:11) from the unitless index (91:15). |
| [Auto demand on all seven purifiers](mcu/crates/purifier-runtime/src/curve_run.rs) | [Controller settings](mcu/crates/purifier-core/src/controller.rs) supply the [anchors and coarse floor](mcu/crates/purifier-core/src/controller/curve_commands.rs). The [curve](mcu/crates/purifier-core/src/curve.rs) interpolates the target and the [ramp](mcu/crates/purifier-core/src/demand_ramp.rs) advances the command. |
| [3H Auto to TIM5](mcu/apps/purifier/src/motor.rs) | [OLED air inputs and demand](mcu/apps/purifier/src/air_control.rs) run the [control cycle](mcu/crates/purifier-runtime/src/cycle.rs). It hands its speed to [`control::run`](mcu/apps/purifier/src/runtime/control.rs), which publishes `DEMAND_RPM`. The [supervisor](mcu/crates/purifier-core/src/motor.rs) and [final contact check](mcu/boards/purifier-boards/src/resources/motor.rs) precede [pulse conversion](mcu/crates/purifier-core/src/fan.rs) and [timer writes](mcu/boards/purifier-boards/src/drivers/fan/gated_timer.rs). |

### Motor protection and settings

| Start with | What it connects |
| --- | --- |
| [OLED contacts and tachometer](mcu/boards/purifier-boards/src/drivers/contacts/mod.rs) | [Shared EXTI vectors](mcu/boards/purifier-boards/src/drivers/contacts/interrupts.rs), immediate stop on opening, separate lid on 4 and 4 Pro and [final interlock](mcu/boards/purifier-boards/src/resources/motor.rs) |
| [3C and 4 Lite contacts and tachometer](mcu/apps/purifier/src/runtime/segments/mod.rs) | The loop samples the filter contact and [tachometer edges](mcu/apps/purifier/src/polled_inputs.rs). [`Appliance<SegmentPanel>`](mcu/apps/purifier/src/lib.rs) cancels power on opening and computes zero demand in the same pass, bypassing the Auto tick. [`waveform`](mcu/apps/purifier/src/runtime/segments/registers.rs) stops the timer. A [SysTick deadline and watchdog](mcu/apps/purifier/src/runtime/segments/boot.rs) protect against a blocked loop. The [settings adapter](mcu/apps/purifier/src/runtime/segments/settings.rs) reads back each write. |
| [Supervisor deadline](mcu/boards/purifier-boards/src/drivers/deadline.rs) | [One-pulse timer](mcu/boards/purifier-boards/src/drivers/supervisor_timer.rs), [rearming policy](mcu/crates/purifier-core/src/deadline.rs) and hardware shutdown |
| [Motor fault recovery](mcu/apps/purifier/src/motor.rs) | [3H retained RAM](mcu/boards/purifier-boards/src/boot/retained_state/ram.rs) and [backup registers](mcu/boards/purifier-boards/src/boot/retained_state/backup_registers.rs) preserve the latch. A 3H [release](mcu/crates/ui/src/keys/panel/release.rs) arms the next [press](mcu/crates/ui/src/keys/panel.rs). [3H effects](mcu/apps/purifier/src/ui/effects.rs) and [other OLED keys](mcu/apps/purifier/src/ui/keys.rs) ask the supervisor to clear the fault. |
| [OLED settings and filter](mcu/apps/purifier/src/storage/mod.rs) | During the [3H full read](mcu/apps/purifier/src/storage/settings/full_image.rs), [Controller](mcu/crates/purifier-core/src/controller.rs) preserves fields set by startup commands. Other OLED boards [restore first](mcu/apps/purifier/src/storage/settings/prefix.rs). The [EEPROM worker](mcu/apps/purifier/src/storage/eeprom.rs) uses [Storage::write_verified](mcu/crates/purifier-storage/src/sync.rs) for readback. |
| [3C and 4 Lite settings](mcu/crates/purifier-storage/src/segmented.rs) | The [filter record](mcu/crates/purifier-storage/src/segmented/filter.rs) has its own readback. [Filter accounting](mcu/apps/purifier/src/filter_usage.rs) converts wear to the units used by each radio. |

### Installed firmware and updates

| Start with | What it connects |
| --- | --- |
| [MIIO GET 91:5 and installed version](mcu/crates/link-service/src/version.rs) | 3H uses the version and build from matching slot metadata. The compiled fallback combines the workspace version and the [build ID injected by xtask](mcu/xtask/src/cargo.rs). The [wire exchange test](mcu/crates/link-service/tests/service91.rs) drives the parser, property lookup and formatter with both sources. |
| [Radio exchange](mcu/crates/link-service/src/host_link.rs) | [Request parsing](mcu/crates/miio-device/src/line.rs), [poll response](mcu/crates/miio-device/src/device/receive.rs), [pending reply](mcu/crates/miio-device/src/device/downlink.rs), [HostLink::poll_tx](mcu/crates/link-service/src/host_link.rs) and its [identity projection](mcu/crates/link-service/src/host_link/property_state.rs), [property lookup in `service91_value`](mcu/crates/miio-device/src/service91.rs) and [formatting in `write_value`](mcu/crates/miio-device/src/wire_value.rs) |
| [Firmware update](mcu/apps/purifier/src/runtime/update.rs) | [Slot entry](mcu/boards/purifier-boards/src/boot/update_entry.rs) and [in-application receiver](mcu/boards/purifier-boards/src/boot/receive.rs). [Update scenarios](sim/cortexsim/tests/update/) for the [3H slot flag](sim/cortexsim/tests/update/slot_flag.rs), [Elite file receiver](sim/cortexsim/tests/update/receiver.rs) and the [loader page mark](sim/cortexsim/tests/update/page_mark.rs) on 4, 4 Pro and Smartmi |

### Adding a purifier

For an OLED revision such as `mb5r` with the electronics of `mb5`, start
with the [product registry](mcu/crates/purifier-models/src/lib.rs).
It lists the edit points and distinguishes two lookups. The [scenario
harness](sim/cortexsim/tests/harness/image.rs) uses the expected board
`mb5`. The [transfer comparison](sim/comparison/purifiers/main.rs)
requires the exact selector `mb5r` in the pinned simulator.

| Responsibility | Edit points |
| --- | --- |
| Firmware | Registry, [feature](mcu/apps/purifier/Cargo.toml), [model binding](mcu/apps/purifier/src/model.rs) and [MIIO identity](mcu/crates/profiles/src/wire.rs) |
| Regression scenarios | [Independent profile](sim/cortexsim/tests/harness/profile.rs), [function table](sim/cortexsim/tests/functions/model_expectations.md) and [CortexSim matrix](.github/workflows/cortexsim.yml) |
| Build and artifacts | [Rust workflow](.github/workflows/rust.yml) build loop and ELF upload paths |
| UART comparison | [Test registration](sim/comparison/purifiers/main.rs), [reference pins](sim/comparison/purifiers.txt) and [independent expectations](sim/comparison/purifiers/profiles.rs) |
| [New hardware design](mcu/boards/purifier-boards/src/board/) | Confirm the memory map, loader, wiring, peripheral configuration and safe outputs before selecting a board |
| [Output profiles](mcu/apps/purifier/src/model.rs) | Motor, buzzer, filter, indicators, particle sensor and air treatment |

## What changes with the Rust firmware

- **[AutoCurve](docs/AUTO_CURVE.md)** runs on all seven purifiers with the
  factory radio or without a host. PM2.5 sets the continuous target. A fresh
  coarse index can raise it. [TVOC](docs/DRIVER_TH.md) can also raise
  demand from a fitted local sensor or a negotiated [external source](docs/EXTERNAL_AIR.md) in ppb.
  Each motor retains its calibrated speeds.
  Sleep starts at minimum. A compatible host can tune the two curves
  independently on all eight profiles.
- **[One display](docs/UI_GALLERY.md)** for all five OLED models. Icons follow what the
  unit can do, and the alerts for the fan, door and cover show the unit itself.
- **[Update progress](docs/UI_GALLERY.md#update-progress)** adds a bar and
  the highest percentage reported by the ESP32. Without a percentage the
  bar stays hidden. The MCU's own firmware transfer has no percentage.
- **[MIIO extensions by board and sensor](docs/MIIO_EXTENSIONS.md#applicability)**
  cover pairing, diagnostics, extra particle readings and conditional controls.
  A compatible host probes `91:1` and reads `91:2` to discover capabilities.
  The table lists prerequisites and effects for each property. The 3C and
  4 Lite expose firmware identity, reset cause, faults, particle readings,
  Identify, curve settings and negotiated external air. The [segment protocol guide](sim/cortexsim/firmware/segmented/README.md#radio-behaviour)
  lists the supported addresses.

## Run the host tests

Install Rust through rustup and make `openssl` available on `PATH` for
the host tests and packer. The [toolchain file](mcu/rust-toolchain.toml)
selects the compiler and both Arm targets. From the repository root, run

```sh
cd mcu
cargo xtask test --locked
```

Host tests run without an appliance or ESP32 SDK. The private EEPROM
comparisons are optional. [Tests of original firmware](sim/stock-bootloader/README.md)
run separately.

## Build a controller

Run the remaining commands in `mcu/`. Install the linker once.

```sh
cargo install flip-link --version 0.1.12 --locked
export XTASK_LOCKED=1
cargo xtask build --board mb3
cargo xtask size --board mb3
```

Choose a selector from the [OLED](#oled-boards) or [segment display](#segment-display-boards) table.
For all eight development images run `cargo xtask artifacts --out target/applications`
with an empty destination. The [CI artifact](docs/CI.md) contains complete unsigned
transfers, raw applications, addresses and SHA-256 sums. It contains no vendor loader.
The [build command](mcu/xtask/src/cargo.rs) selects the target, features and build ID.
The [board reference](docs/BUILD_TARGETS.md) lists the output paths.
Only `mb3` produces a [3H slot image](docs/IMAGE_FORMAT.md) for the original
bootloader. **Do not flash an ELF, nor the
file of a model without a [run on a real unit](docs/UNITS.md).** [Installation, restoration and release](docs/INSTALL_AND_RELEASE.md)
has the steps.

## Run a virtual purifier

The tests run on [CortexSim](https://github.com/IoT-Liberator/CortexSim), which Cargo
builds from a pinned revision. For example, to pack and verify Elite and run
its local tests, use

```sh
cargo xtask pack --board meb1
cargo xtask verify --board meb1 target/pack/meb1.bin
cargo xtask sim --board meb1
```

`sim` packs the image, prints its SHA-256 and runs the scenarios of the board on
that file with a simulated MIIO peer. On all five OLED boards, the
[startup test](sim/cortexsim/tests/startup.rs) checks the selected vector
tables and recovery from an inconsistent EEPROM read. The
[particle test](sim/cortexsim/tests/particles.rs) checks that a corrupt
H44 frame leaves the reading unchanged and a good one restores the stream.
These tests do not establish that a physical bootloader accepts the image.

## Documentation

- [Source readability](docs/SOURCE_READABILITY.md) defines how to evaluate a first reading and distinguish evidence from inference.
- [Release notes](CHANGELOG.md) list what changed for each model.
- [Documentation index](docs/README.md) groups the hardware, driver, control,
  protocol and test references by task and model.
- [Fan](docs/FAN.md) and [humidifier](docs/HUMIDIFIER.md) cover controls,
  serial exchanges, fault handling and restart behavior for each revision.
- [Purifier motor supervision](docs/SUPERVISOR.md) explains how door contacts, speed
  limits and tachometer feedback affect a fan request.
- [Local validation](docs/LOCAL_VALIDATION.md) covers host tests and simulation.
  [Original firmware tests](sim/stock-bootloader/README.md#original-firmware-startup)
  check the model, version announcement and first subsequent poll on
  all eight board profiles. Only the 3H reference includes its loader. The separate
  [loader suite](sim/stock-bootloader/README.md#3h-loader) covers 3H slot
  selection and recovery.
- [MIIO and service 91](docs/LINK_SERVICE.md) describe the serial connection.
  [Xiaomi-ESP32-Matter](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter)
  contains the Wi-Fi and Matter firmware. It also works with the original
  MCU application of a 3H. [Two-processor tests](docs/END_TO_END_SIMULATION.md)
  pair it with all five OLED controllers. The two-processor update tests cover the 3H.

## License

The Rust workspace uses the [Apache License 2.0](LICENSE).
The display includes glyphs generated from Inter. See the
[font notice](mcu/crates/ui/assets/LICENSE-OFL-copyright.txt) and
[display asset notes](docs/UI_OLED.md).
