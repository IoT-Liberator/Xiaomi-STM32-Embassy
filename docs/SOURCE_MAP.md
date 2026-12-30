# Reading the firmware

[Applications and startup](#applications-and-startup) · [Particle readings and Auto](#particle-readings-and-auto) · [Motor protection and settings](#motor-protection-and-settings) · [Installed version and updates](#installed-firmware-and-updates) · [Adding a purifier](#adding-a-purifier)

## Applications and startup

Match the reported model to an [OLED controller](LINK_SERVICE.md#startup),
[segment panel](LINK_SERVICE.md#segment-panel-exchange) or
[Smartmi fan or humidifier](SMARTMI_BOARDS.md#products-and-reference-revisions).
Use the [build targets](BUILD_TARGETS.md) to find the image and linker layout.

| Start with | What it connects |
| --- | --- |
| [Standing fan](../mcu/apps/fan/src/lib.rs) | [Wind and gear selection](../mcu/apps/fan/src/wind.rs), [panel actions](../mcu/apps/fan/src/panel.rs) and [restart preferences](../mcu/apps/fan/src/settings.rs) |
| [Humidifier](../mcu/apps/humidifier/src/lib.rs) | [Water, climate and demand](../mcu/apps/humidifier/src/control.rs) and [numeric properties](../mcu/apps/humidifier/src/properties.rs) |
| [Shared Smartmi link](../mcu/crates/smartmi-link/src/lib.rs) | [Radio identities](../mcu/crates/smartmi-link/src/identity.rs), [polling and events](../mcu/crates/smartmi-link/src/session.rs) and [UART tests](../sim/cortexsim/tests/fan_humidifier/) |
| [Purifier build command](../mcu/xtask/src/main.rs) | [Cargo options](../mcu/xtask/src/cargo.rs), [application feature](../mcu/apps/purifier/Cargo.toml) and [linker selection](../mcu/apps/purifier/build.rs) |
| [OLED application entry](../mcu/apps/purifier/src/main.rs) | [Slot handoff](../mcu/apps/purifier/src/boot/slot_entry.rs), [task startup](../mcu/apps/purifier/src/runtime/ports.rs) and [common control loop](../mcu/apps/purifier/src/runtime/control.rs) |
| [OLED board resources](../mcu/boards/purifier-boards/src/resources/mod.rs) | One set of ports per OLED board, handed to tasks by [startup](../mcu/apps/purifier/src/runtime/ports.rs) |
| [Appliance](../mcu/apps/purifier/src/lib.rs) | [`Appliance::with_segments`](../mcu/apps/purifier/src/numeric.rs) binds the common controller to the [segment keys](../mcu/apps/purifier/src/segment_keys.rs), [display](../mcu/apps/purifier/src/segment_display.rs) and [numeric MIoT endpoint](../mcu/apps/purifier/src/miio/numeric/mod.rs). [Identity::respond](../mcu/crates/miot-session/src/identity.rs) routes ordinary commands to the [numeric parser](../mcu/crates/miot-session/src/numeric.rs). [Motor scenarios](../sim/cortexsim/tests/segmented/motor.rs) include `contact_during_boot`, `contact_in_each_mode` and contact opening during radio traffic. |
| [3C and 4 Lite control loop](../mcu/apps/purifier/src/runtime/segments/mod.rs) | [Polled inputs](../mcu/apps/purifier/src/polling/particles.rs) supply PM2.5. A fresh H44 index raises the Auto minimum independently of the radio. The contact and tachometer paths are under [Motor protection and settings](#motor-protection-and-settings). |

## Particle readings and Auto

[Follow a 3H sample to the TIM5 registers](DRIVERS_DOOR_FAN.md#worked-example-with-the-3h-reference-calibration).
The worked example shows how an RPM request becomes a period and pulse width.

The common UART decoder identifies a frame format from its header. Sensor
capabilities depend on validated data and identification. A frame's
measurement time travels with its values. Radio retention during a planned
sensor sleep cannot extend the Auto index or its display lifetime.

| Start with | What it connects |
| --- | --- |
| [Particle reception](../mcu/apps/purifier/src/sensors/particles.rs) | [Buffered UART](../mcu/apps/purifier/src/sensors/particles.rs) and [polling](../mcu/apps/purifier/src/polling/particles.rs) feed the [same driver](../mcu/crates/drivers/pms/src/driver.rs). It owns [validation and resynchronization](../mcu/crates/drivers/pms/src/parser.rs), [Cubic requests and recovery](../mcu/crates/drivers/pms/src/control.rs) and the original frame timestamp. [Channel projection](../mcu/crates/product-inputs/src/particles.rs) shares calibrated readings across boards. The [radio view](../mcu/crates/link-service/src/host_link/property_state.rs) applies model-specific PM2.5 encodings. |
| [Local gas measurements](../mcu/apps/purifier/src/sensors/gas.rs) | [IAQ validation and adaptive VOC index](../mcu/crates/product-inputs/src/gas.rs) feed the [gas response and fallback estimate](../mcu/crates/external-air/src/gas.rs). [Auto](../mcu/crates/external-air/src/control.rs) compares local gas and particle demand even without a radio. Service 91 exposes fresh native ppb at 91:16 or a clearly separate estimate at 91:17. |
| [Cooperative Auto](EXTERNAL_AIR.md) | The [OLED session](../mcu/crates/link-service/src/host_link/external_air_session.rs) and [segment session](../mcu/apps/purifier/src/miio/numeric/air.rs) share [source lifetimes](../mcu/crates/external-air/src/lib.rs) and [demand](../mcu/crates/external-air/src/control.rs). The [OLED](../mcu/crates/ui/src/panel/sources.rs) can show the contributors. Physical sensor properties remain local. |
| [Particle diagnostics](PARTICLE_DIAGNOSTICS.md) | The [Rust LAN client](../tools/sensor/src/main.rs) reads the [monitor](../mcu/crates/particle-diagnostics/src/lib.rs) over service 91. [Capture](../mcu/crates/particle-diagnostics/src/capture.rs) precedes parsing. [Radio write admission](../mcu/crates/link-service/src/host_link/write_service91.rs) supplies the origin for the monitor's [active-operation grant check](../mcu/crates/particle-diagnostics/src/wire.rs). |
| [Sample lifetime](../mcu/crates/purifier-core/src/freshness.rs) | `PM_STALE_MS` applies from the final byte. [Fresh readings](../mcu/crates/purifier-runtime/src/fresh_readings.rs) and the [control cycle](../mcu/crates/purifier-runtime/src/cycle.rs) handle expiry. [UART scenarios](../sim/cortexsim/tests/particles.rs) exercise corruption, silence and recovery. |
| [Panel input](PANEL_INPUT.md) | The [press clock](../mcu/crates/purifier-core/src/panel/tracker.rs) times both [segment keys](../mcu/apps/purifier/src/segment_keys.rs) and [OLED gestures](../mcu/crates/ui/src/keys/panel.rs). The OLED [panel coordinator](../mcu/apps/purifier/src/ui/panel.rs) applies effects and sends snapshots to the [display task](../mcu/apps/purifier/src/ui/display.rs). |
| [H44 index](../mcu/crates/drivers/pms/src/channels.rs) | All OLED boards share [channel selection](../mcu/crates/ui/src/panel/product.rs) and the [four-segment bar](../mcu/crates/ui/src/ui.rs). [Service 91](../mcu/crates/miio-device/src/service91.rs) separates the numeric PM10 compatibility field (91:11) from the unitless index (91:15). |
| [Auto demand on all seven purifiers](../mcu/crates/purifier-runtime/src/curve_run.rs) | [Controller settings](../mcu/crates/purifier-core/src/controller.rs) supply the [anchors and coarse floor](../mcu/crates/purifier-core/src/controller/curve_commands.rs). The [curve](../mcu/crates/purifier-core/src/curve.rs) interpolates the target and the [ramp](../mcu/crates/purifier-core/src/demand_ramp.rs) advances the command. |
| [Auto demand to motor timer](../mcu/apps/purifier/src/motor/mod.rs) | [Cycle::step](../mcu/crates/purifier-runtime/src/cycle.rs) supplies RPM to [MotorLoop::drive](../mcu/crates/purifier-core/src/motor.rs). On OLED controllers, [motor::request](../mcu/apps/purifier/src/motor/outputs.rs) publishes to the [Requests mailbox](../mcu/crates/purifier-runtime/src/motor.rs). The [supervisor](../mcu/crates/purifier-core/src/motor.rs) and [final contact check](../mcu/boards/purifier-boards/src/resources/motor.rs) precede [pulse conversion](../mcu/crates/purifier-core/src/fan.rs) and [timer writes](../mcu/boards/purifier-boards/src/drivers/fan/gated_timer.rs) such as TIM5 on 3H. |

## Motor protection and settings

| Start with | What it connects |
| --- | --- |
| [OLED contacts and tachometer](../mcu/boards/purifier-boards/src/drivers/contacts/mod.rs) | [Shared EXTI vectors](../mcu/boards/purifier-boards/src/drivers/contacts/interrupts.rs), immediate stop on opening, separate lid on 4 and 4 Pro and [final interlock](../mcu/boards/purifier-boards/src/resources/motor.rs) |
| [3C and 4 Lite contacts and tachometer](../mcu/apps/purifier/src/runtime/segments/mod.rs) | The loop samples the filter contact and [tachometer edges](../mcu/apps/purifier/src/polling/motor.rs). [`Appliance<Numeric>`](../mcu/apps/purifier/src/numeric.rs) cancels power on opening and computes zero demand in the same pass, bypassing the Auto tick. [`waveform`](../mcu/apps/purifier/src/runtime/segments/registers.rs) stops the timer. A [SysTick deadline and watchdog](../mcu/apps/purifier/src/runtime/segments/boot.rs) protect against a blocked loop. The [settings adapter](../mcu/apps/purifier/src/runtime/segments/settings.rs) reads back each write. |
| [Supervisor deadline](../mcu/boards/purifier-boards/src/drivers/deadline.rs) | [One-pulse timer](../mcu/boards/purifier-boards/src/drivers/supervisor_timer.rs), [rearming policy](../mcu/crates/purifier-core/src/deadline.rs) and hardware shutdown |
| [Motor fault recovery](../mcu/apps/purifier/src/motor/mod.rs) | [3H retained RAM](../mcu/boards/purifier-boards/src/boot/retained_state/ram.rs) and [backup registers](../mcu/boards/purifier-boards/src/boot/retained_state/backup_registers.rs) preserve the latch. On each OLED a [release](../mcu/crates/ui/src/keys/panel/release.rs) arms the next [press](../mcu/crates/ui/src/keys/panel.rs). The [effect handler](../mcu/apps/purifier/src/ui/effects.rs) requests a restart. The motor supervisor checks the local restart policy and interlocks. |
| [OLED settings and filter](../mcu/apps/purifier/src/storage/mod.rs) | [Settings](../mcu/apps/purifier/src/storage/settings.rs) merges the boot record with input through [Controller::restore_untouched](../mcu/crates/purifier-core/src/controller.rs). The [EEPROM worker](../mcu/apps/purifier/src/storage/eeprom.rs) uses [verified writes](../mcu/crates/purifier-storage/src/sync.rs). The [filter account](../mcu/apps/purifier/src/filter/account.rs) supplies the optional [UID and wear mirror](../mcu/apps/purifier/src/storage/filter_mirror.rs). |
| [3C and 4 Lite settings](../mcu/crates/purifier-storage/src/segmented.rs) | The [record adapter](../mcu/apps/purifier/src/runtime/segments/settings.rs) consults the same [Controller::untouched](../mcu/crates/purifier-core/src/controller.rs) rule. The [filter record](../mcu/crates/purifier-storage/src/segmented/filter.rs) has its own readback. [Reporting](../mcu/apps/purifier/src/filter/numeric_usage.rs) converts [accumulated wear](../mcu/crates/purifier-core/src/filter.rs) to the units used by each radio. |

### Filter usage

Start at [filter/mod.rs](../mcu/apps/purifier/src/filter/mod.rs). Both drive paths
use [WearClock](../mcu/crates/purifier-core/src/filter.rs). The segment panels
[report the counter](../mcu/apps/purifier/src/filter/numeric_usage.rs) in hours or days
and save it in [EEPROM records](FILTER_LIFE.md#3c-and-4-lite).

On all five OLED profiles, [reader events](../mcu/apps/purifier/src/filter/tag.rs)
update [one account](../mcu/apps/purifier/src/filter/account.rs). The
[reader task](../mcu/apps/purifier/src/storage/tag_task.rs) submits checkpoints and
explicit requests to the [tag writer](../mcu/crates/purifier-sensors/src/rfid.rs).
On 3H the [mirror adapter](../mcu/apps/purifier/src/storage/filter_mirror.rs)
also hands the UID and use to the [EEPROM queue](../mcu/apps/purifier/src/storage/eeprom/filter_queue.rs).
The [checkpoint scenarios](../sim/cortexsim/tests/filter/checkpoint.rs) exercise both paths.

## Installed firmware and updates

For `range_get 91 62`, start at the [query parser](../mcu/crates/miio-device/src/range.rs).
The [OLED resolver](../mcu/crates/miio-device/src/profile/ranges.rs) and
[segment resolver](../mcu/apps/purifier/src/miio/numeric/range.rs) describe GET and SET
independently. The [contract](MIIO_EXTENSIONS.md#numeric-domains) shows the wire format.

| Start with | What it connects |
| --- | --- |
| [MIIO GET 91:5](../mcu/apps/purifier/src/miio/mod.rs) | [Both UART adapters](../mcu/apps/purifier/tests/miio.rs) expose the [installed version](../mcu/crates/link-service/src/firmware_version.rs). [Startup identity](../mcu/apps/purifier/src/runtime/mod.rs) uses the version and build from matching slot metadata on 3H. The compiled fallback combines the workspace version and the [build ID injected by xtask](../mcu/xtask/src/cargo.rs). The [wire exchange test](../mcu/crates/link-service/tests/service91.rs) drives the parser, property lookup and formatter with both sources. |
| [Radio exchange](../mcu/crates/link-service/src/host_link.rs) | [Request parsing](../mcu/crates/miio-device/src/line.rs), [poll response](../mcu/crates/miio-device/src/device/receive.rs), [pending reply](../mcu/crates/miio-device/src/device/downlink.rs), [HostLink::poll_tx](../mcu/crates/link-service/src/host_link.rs) and its [identity projection](../mcu/crates/link-service/src/host_link/property_state.rs), [property lookup in `service91_value`](../mcu/crates/miio-device/src/service91.rs) and [formatting in `write_value`](../mcu/crates/miio-device/src/wire_value.rs) |
| [Firmware update](../mcu/apps/purifier/src/runtime/update.rs) | [Slot entry](../mcu/boards/purifier-boards/src/boot/update_entry.rs) and [in-application receiver](../mcu/boards/purifier-boards/src/boot/receive.rs). [Update scenarios by receiver](../sim/cortexsim/tests/update/main.rs) for the [3H slot flag](../sim/cortexsim/tests/update/slot_flag.rs), [Elite file receiver](../sim/cortexsim/tests/update/receiver.rs) and the [loader page mark](../sim/cortexsim/tests/update/page_mark.rs) on 4, 4 Pro and Smartmi |

## Adding a purifier

For an OLED revision such as `mb5r` with the electronics of `mb5`, start
with the [product registry](../mcu/crates/purifier-models/src/lib.rs).
It distinguishes two lookups. The [scenario
harness](../sim/cortexsim/tests/harness/image.rs) uses the expected board
`mb5`. The [transfer comparison](../sim/comparison/purifiers/main.rs)
requires the exact selector `mb5r` in the pinned simulator.

Check the [settings contract](../mcu/apps/purifier/tests/miio.rs) when
registering a profile. Its wire dialect determines the properties the host
can request. The EEPROM layout maps those properties to stored words.
The motor profile independently determines whether the drive accepts
per-unit speed levels. A motor calibration never grants access to a counter.

| Responsibility | Edit points |
| --- | --- |
| Firmware | Registry, [feature](../mcu/apps/purifier/Cargo.toml) and [MIIO identity](../mcu/crates/profiles/src/wire.rs). The [build script](../mcu/apps/purifier/build.rs) supplies the selected identity to the application. |
| Regression scenarios | [Independent profile](../sim/cortexsim/tests/harness/profile.rs), [function table](../sim/cortexsim/tests/functions/model_expectations.md) and [CortexSim matrix](../.github/workflows/cortexsim.yml) |
| Build and artifacts | [Rust workflow](../.github/workflows/rust.yml) build loop and ELF upload paths |
| UART comparison | [Test registration](../sim/comparison/purifiers/main.rs), [reference pins](../sim/comparison/purifiers.txt) and [independent expectations](../sim/comparison/purifiers/profiles.rs) |
| [New hardware design](../mcu/boards/purifier-boards/src/board/) | Confirm the memory map, loader, wiring, peripheral configuration and safe outputs before selecting a board |
| [Output profiles](../mcu/apps/purifier/src/model.rs) | Motor, buzzer, filter, indicators, particle sensor and air treatment |

For the shared design, bind the new selector to the existing board feature.
The [image tests](../mcu/crates/purifier-models/src/lib.rs) exercise every
transfer as both writer and reader. Give the new selector its own column in
the [function matrix](../sim/cortexsim/tests/functions/model_expectations.md).
Review the affected [scenarios](../mcu/xtask/src/sim.rs) and [fault injections](../sim/cortexsim/defects/).
A physical board match alone cannot establish packet grouping, update
support or release eligibility.

For a new design, verify the [clock and pins](../mcu/boards/purifier-boards/src/board/),
[initial output levels](../mcu/boards/purifier-boards/src/init.rs),
[peripheral drivers](../mcu/boards/purifier-boards/src/drivers/),
[boot path](../mcu/boards/purifier-boards/src/boot/) and [register expectations](../sim/cortexsim/examples/check_elf.rs).
Review the [motor profile](../mcu/crates/profiles/src/motor.rs),
[settings codec](../mcu/crates/purifier-storage/src/layout.rs) and
[panel](../mcu/crates/ui/src/panel/product.rs) against board evidence.
Confirm the exact transfer selector in CortexSim before adding an
[OEM comparison](../sim/comparison/README.md). Record [physical results](UNITS.md)
separately before reviewing [release eligibility](INSTALL_AND_RELEASE.md).
