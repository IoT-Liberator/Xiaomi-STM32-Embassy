# Reading the firmware

[Applications and startup](#applications-and-startup) · [Particle readings and Auto](#particle-readings-and-auto) · [Motor protection and settings](#motor-protection-and-settings) · [Installed firmware and updates](#installed-firmware-and-updates) · [Adding a purifier](#adding-a-purifier)

## Product, board and processor

Begin with a [product](../products/README.md). For example, the
[Mi Air Purifier 3H](../../mcu/products/purifier/mb3/mod.rs) selects
[AC-M6-B01](../../mcu/boards/purifier/ac_m6_b01.rs). The
board declaration groups the buses, devices and other signals by physical component. Its [processor](../../mcu/processors/stm32f412/mod.rs)
defines the clock limits and memory banks.

| Question | Follow |
| --- | --- |
| What frequency drives the display? | [Timing limits](../../mcu/crates/drivers/timing.rs) → [SPI divider](../../mcu/crates/bus-config/src/spi.rs) → [HAL configuration](../../mcu/boards/purifier-boards/src/board/pinout.rs) → [resolved rates](../drivers/displays/oled.md) |
| How are pins and peripherals claimed? | [Board schematic](../../mcu/boards/purifier/ac_m6_b01.rs) → [product resource composer](../../mcu/products/purifier/resources.rs) → [resolver](../../mcu/processors/resources/mod.rs) → [HAL binding](../../mcu/boards/purifier-boards/src/board/pinout.rs) or [register settings](../../mcu/products/purifier/segment_resources.rs) |
| What determines the timer clocks? | [Board oscillator and requested frequency](../../mcu/boards/purifier/ac_m6_b01.rs) → [clock resolver](../../mcu/crates/bus-config/src/clock.rs) → [board adapter](../../mcu/boards/purifier-boards/src/clocks/mod.rs) |
| Where do the vectors go? | [Loader](../../mcu/loaders/purifier.rs) → [memory layout](../../mcu/products/purifier/memory.rs) → [linker generation](../../mcu/apps/purifier/build/linker.rs) |
| Where are RPM and airflow calibrated? | [3H tables](../../mcu/products/purifier/mb3/motor.rs) → [per-unit calibration](../../mcu/products/purifier/calibration.rs) → [filter accounting](../../mcu/apps/purifier/src/filter/account.rs) |
| How does 4 Lite run? | [Cooperative execution](../../mcu/products/purifier/rmb1/mod.rs) → [polling adapter](../../mcu/apps/purifier/src/runtime/cooperative/mod.rs) → [common cycle](../../mcu/crates/purifier-runtime/src/cycle.rs) |

## Applications and startup

Match the reported model to an [OLED controller](../protocols/miio/README.md#startup),
[segment panel](../protocols/miio/README.md#segment-panel-exchange) or
[Smartmi fan or humidifier](../boards/smartmi.md#products-and-reference-revisions).
Use the [build targets](build-targets.md) to find the image and linker layout.

| Start with | What it connects |
| --- | --- |
| [Standing fan](../../mcu/apps/fan/src/lib.rs) | [Wind and gear selection](../../mcu/apps/fan/src/wind.rs), [panel actions](../../mcu/apps/fan/src/panel.rs) and [restart preferences](../../mcu/apps/fan/src/settings.rs) |
| [Humidifier](../../mcu/apps/humidifier/src/lib.rs) | [Water, climate and demand](../../mcu/apps/humidifier/src/control.rs) and [numeric properties](../../mcu/apps/humidifier/src/properties.rs) |
| [Shared Smartmi link](../../mcu/crates/smartmi-link/src/lib.rs) | [Protocol and revision types](../../mcu/crates/smartmi-link/src/identity.rs), [polling and events](../../mcu/crates/smartmi-link/src/session.rs) and [UART tests](../../sim/cortexsim/tests/fan_humidifier/) |
| [Purifier build command](../../mcu/xtask/src/main.rs) | [Resolved Cargo features](../../mcu/xtask/src/board.rs), [purifier ELF checks](../../mcu/xtask/src/purifier.rs), [native packing](../../mcu/xtask/src/pack.rs), [application features](../../mcu/apps/purifier/Cargo.toml) and [linker selection](../../mcu/apps/purifier/build.rs) |
| [OLED application entry](../../mcu/apps/purifier/src/main.rs) | [Slot handoff](../../mcu/apps/purifier/src/boot/slot_entry.rs), [task startup](../../mcu/apps/purifier/src/runtime/ports.rs) and [common control loop](../../mcu/apps/purifier/src/runtime/control.rs) |
| [OLED board resources](../../mcu/boards/purifier-boards/src/resources/mod.rs) | One set of ports per OLED board, handed to tasks by [startup](../../mcu/apps/purifier/src/runtime/ports.rs) |
| [Appliance](../../mcu/apps/purifier/src/lib.rs) | [`Appliance::with_segments`](../../mcu/apps/purifier/src/numeric.rs) binds the common controller to the [segment keys](../../mcu/apps/purifier/src/segment_keys.rs), [display](../../mcu/apps/purifier/src/segment_display.rs) and [numeric MIoT endpoint](../../mcu/apps/purifier/src/miio/numeric/mod.rs). [Identity::respond](../../mcu/crates/miot-session/src/identity.rs) routes ordinary commands to the [numeric parser](../../mcu/crates/miot-session/src/numeric.rs). [Motor scenarios](../../sim/cortexsim/tests/segmented/motor.rs) include `contact_during_boot`, `contact_in_each_mode` and contact opening during radio traffic. |
| [3C and 4 Lite control loop](../../mcu/apps/purifier/src/runtime/cooperative/mod.rs) | [Polled inputs](../../mcu/apps/purifier/src/polling/particles.rs) supply PM2.5. A fresh H44 index raises the Auto minimum independently of the radio. The contact and tachometer paths are under [Motor protection and settings](#motor-protection-and-settings). |

## Particle readings and Auto

[Follow a 3H sample to the TIM5 registers](../drivers/motors/contacts-and-feedback.md#worked-example-with-the-3h-reference-calibration).
The worked example shows how an RPM request becomes a period and pulse width.

The common UART decoder identifies a frame format from its header. Sensor
capabilities depend on validated data and identification. A frame's
measurement time travels with its values. Radio retention during a planned
sensor sleep cannot extend the Auto index or its display lifetime.

| Start with | What it connects |
| --- | --- |
| [Particle reception](../../mcu/apps/purifier/src/sensors/particles.rs) | [Buffered UART](../../mcu/apps/purifier/src/sensors/particles.rs) and [polling](../../mcu/apps/purifier/src/polling/particles.rs) feed the [same driver](../../mcu/crates/drivers/pms/src/driver.rs). It owns [validation and resynchronization](../../mcu/crates/drivers/pms/src/parser.rs), [Cubic requests and recovery](../../mcu/crates/drivers/pms/src/control.rs) and the original frame timestamp. [Channel projection](../../mcu/crates/product-inputs/src/particles.rs) shares calibrated readings across boards. The [radio view](../../mcu/crates/link-service/src/host_link/property_state.rs) applies model-specific PM2.5 encodings. |
| [Local gas measurements](../../mcu/apps/purifier/src/sensors/gas.rs) | [IAQ validation and adaptive VOC index](../../mcu/crates/product-inputs/src/gas.rs) feed the [gas response and fallback estimate](../../mcu/crates/external-air/src/gas.rs). [Auto](../../mcu/crates/external-air/src/control.rs) compares local gas and particle demand even without a radio. Service 91 exposes fresh native ppb at 91:16 or a clearly separate estimate at 91:17. |
| [Cooperative Auto](../protocols/service-91/external-air.md) | The [OLED session](../../mcu/crates/link-service/src/host_link/external_air_session.rs) and [segment session](../../mcu/apps/purifier/src/miio/numeric/air.rs) share [source lifetimes](../../mcu/crates/external-air/src/lib.rs) and [demand](../../mcu/crates/external-air/src/control.rs). The [OLED](../../mcu/crates/ui/src/panel/sources.rs) can show the contributors. Physical sensor properties remain local. |
| [Particle diagnostics](../protocols/service-91/particle-diagnostics.md) | The [Rust LAN client](../../tools/sensor/src/main.rs) reads the [monitor](../../mcu/crates/particle-diagnostics/src/lib.rs) over service 91. [Capture](../../mcu/crates/particle-diagnostics/src/capture.rs) precedes parsing. [Radio write admission](../../mcu/crates/link-service/src/host_link/write_service91.rs) supplies the origin for the monitor's [active-operation grant check](../../mcu/crates/particle-diagnostics/src/wire.rs). |
| [Sample lifetime](../../mcu/crates/purifier-core/src/freshness.rs) | `PM_STALE_MS` applies from the final byte. [Fresh readings](../../mcu/crates/purifier-runtime/src/fresh_readings.rs) and the [control cycle](../../mcu/crates/purifier-runtime/src/cycle.rs) handle expiry. [UART scenarios](../../sim/cortexsim/tests/particles.rs) exercise corruption, silence and recovery. |
| [Panel input](../apps/purifier/controls.md) | The [press clock](../../mcu/crates/purifier-core/src/panel/tracker.rs) times both [segment keys](../../mcu/apps/purifier/src/segment_keys.rs) and [OLED gestures](../../mcu/crates/ui/src/keys/panel.rs). The OLED [panel coordinator](../../mcu/apps/purifier/src/ui/panel.rs) applies effects and sends snapshots to the [display task](../../mcu/apps/purifier/src/ui/display.rs). |
| [H44 index](../../mcu/crates/drivers/pms/src/channels.rs) | All OLED boards share [channel selection](../../mcu/crates/ui/src/panel/product.rs) and the [four-segment bar](../../mcu/crates/ui/src/ui.rs). [Service 91](../../mcu/crates/miio-device/src/service91.rs) separates the numeric PM10 compatibility field (91:11) from the unitless index (91:15). |
| [Auto demand on all seven purifiers](../../mcu/crates/purifier-runtime/src/curve_run.rs) | [Controller settings](../../mcu/crates/purifier-core/src/controller.rs) supply the [anchors and coarse floor](../../mcu/crates/purifier-core/src/controller/curve_commands.rs). The [curve](../../mcu/crates/purifier-core/src/curve.rs) interpolates the target and the [ramp](../../mcu/crates/purifier-core/src/demand_ramp.rs) advances the command. |
| [Auto demand to motor timer](../../mcu/apps/purifier/src/motor/interrupt.rs) | [Cycle::step](../../mcu/crates/purifier-runtime/src/cycle.rs) supplies RPM to [MotorLoop::drive](../../mcu/crates/purifier-core/src/motor.rs). On OLED controllers, [motor::request](../../mcu/apps/purifier/src/motor/outputs.rs) publishes to the [Requests mailbox](../../mcu/crates/purifier-runtime/src/motor.rs). The [supervisor](../../mcu/crates/purifier-core/src/motor.rs) and [final contact check](../../mcu/boards/purifier-boards/src/resources/motor.rs) precede [pulse conversion](../../mcu/crates/purifier-core/src/fan.rs) and [timer writes](../../mcu/boards/purifier-boards/src/drivers/fan/gated_timer.rs) such as TIM5 on 3H. |

## Motor protection and settings

| Start with | What it connects |
| --- | --- |
| [OLED contacts and tachometer](../../mcu/boards/purifier-boards/src/drivers/contacts/mod.rs) | [Shared EXTI vectors](../../mcu/boards/purifier-boards/src/drivers/contacts/interrupts.rs), immediate stop on opening, separate lid on 4 and 4 Pro and [final interlock](../../mcu/boards/purifier-boards/src/resources/motor.rs) |
| [3C and 4 Lite contacts and tachometer](../../mcu/apps/purifier/src/runtime/cooperative/mod.rs) | The loop samples the filter contact and [tachometer edges](../../mcu/apps/purifier/src/motor/polled.rs). [`Appliance<Numeric>`](../../mcu/apps/purifier/src/numeric.rs) cancels power on opening and computes zero demand in the same pass, bypassing the Auto tick. [`waveform`](../../mcu/apps/purifier/src/runtime/cooperative/registers.rs) stops the timer. A [SysTick deadline and watchdog](../../mcu/apps/purifier/src/runtime/cooperative/boot.rs) protect against a blocked loop. The [settings adapter](../../mcu/apps/purifier/src/runtime/cooperative/settings.rs) reads back each write. |
| [Supervisor deadline](../../mcu/boards/purifier-boards/src/drivers/deadline.rs) | [One-pulse timer](../../mcu/boards/purifier-boards/src/drivers/supervisor_timer.rs), [rearming policy](../../mcu/crates/purifier-core/src/deadline.rs) and hardware shutdown |
| [Motor fault recovery](../../mcu/apps/purifier/src/motor/interrupt.rs) | [3H retained RAM](../../mcu/boards/purifier-boards/src/boot/retained_state/ram.rs) and [backup registers](../../mcu/boards/purifier-boards/src/boot/retained_state/backup_registers.rs) preserve the latch. On each OLED a [release](../../mcu/crates/ui/src/keys/panel/release.rs) arms the next [press](../../mcu/crates/ui/src/keys/panel.rs). The [effect handler](../../mcu/apps/purifier/src/ui/effects.rs) requests a restart. The motor supervisor checks the local restart policy and interlocks. |
| [EEPROM preferences](../../mcu/apps/purifier/src/storage/mod.rs) | [Settings](../../mcu/apps/purifier/src/storage/settings.rs) merges the boot record with input through [Controller::restore_untouched](../../mcu/crates/purifier-core/src/controller.rs). The [EEPROM worker](../../mcu/apps/purifier/src/storage/eeprom.rs) uses [verified writes](../../mcu/crates/purifier-storage/src/sync.rs). |
| [Sparse settings](../../mcu/crates/purifier-storage/src/sparse.rs) | The [polled adapter](../../mcu/apps/purifier/src/runtime/cooperative/settings.rs) and [shared-bus adapter](../../mcu/apps/purifier/src/storage/sparse.rs) consult the same [Controller::untouched](../../mcu/crates/purifier-core/src/controller.rs) rule. The [filter record](../../mcu/crates/purifier-storage/src/sparse/filter.rs) has its own readback. [Reporting](../../mcu/apps/purifier/src/filter/numeric_usage.rs) converts [accumulated wear](../../mcu/crates/purifier-core/src/filter.rs) to the units used by each radio. |

### Filter usage

For boot reconciliation, start at
[filter_mirror::restore](../../mcu/apps/purifier/src/storage/filter_mirror.rs).
The [control pass](../../mcu/apps/purifier/src/runtime/control.rs) advances the [settings owner](../../mcu/apps/purifier/src/storage/mod.rs),
which calls it once after the initial EEPROM read. When the layout includes a mirror, the
[queue adapter](../../mcu/apps/purifier/src/storage/eeprom/filter_queue.rs)
supplies the UID, accumulated seconds and interrupted-write status.
[TagAccount::read](../../mcu/apps/purifier/src/filter/account.rs) reconciles
the next readable tag. For the same UID the larger valid duration wins.
A deliberately lower value needs an explicit adjustment for that tag.

Both drive paths [charge applied drive](../../mcu/apps/purifier/src/filter/mod.rs)
through [WearClock](../../mcu/crates/purifier-core/src/filter.rs).
On profiles with a reader, [reader events](../../mcu/apps/purifier/src/filter/tag.rs)
update that account. The [reader task](../../mcu/apps/purifier/src/storage/tag_task.rs)
directs writes to the [tag writer](../../mcu/crates/purifier-sensors/src/rfid.rs).
For mirrored records, `filter_mirror::observe` submits the reconciled UID and
duration for [ordered persistence](../../mcu/crates/purifier-storage/src/sync/filter_binding.rs).
3C and 4 Lite [report use](../../mcu/apps/purifier/src/filter/numeric_usage.rs)
in hours or days and save it in [EEPROM records](../apps/purifier/filter-life.md#3c-and-4-lite).
The [checkpoint scenarios](../../sim/cortexsim/tests/filter/checkpoint.rs) exercise both paths.

## Installed firmware and updates

For `range_get 91 62`, start at the [query parser](../../mcu/crates/miio-device/src/range.rs).
The [OLED resolver](../../mcu/crates/miio-device/src/profile/ranges.rs) and
[segment resolver](../../mcu/apps/purifier/src/miio/numeric/range.rs) describe GET and SET
independently. The [contract](../protocols/service-91/README.md#numeric-domains) shows the wire format.

| Start with | What it connects |
| --- | --- |
| [MIIO GET 91:5](../../mcu/apps/purifier/src/miio/mod.rs) | The [buffered adapter](../../mcu/apps/purifier/src/runtime/mod.rs) captures the version at startup. The [numeric adapter](../../mcu/apps/purifier/src/miio/numeric/service91.rs) reads it when handling `Property::Firmware`. [Both](../../mcu/apps/purifier/tests/miio.rs) use [FwVersion::running](../../mcu/crates/link-service/src/firmware_version.rs), which combines the workspace version with the [build ID injected by xtask](../../mcu/xtask/src/cargo.rs). The [wire exchange](../../mcu/crates/link-service/tests/service91.rs) and [slot metadata tests](../../sim/cortexsim/tests/update/slot_flag.rs) distinguish the application version from the transfer identity. |
| [Radio exchange](../../mcu/crates/link-service/src/host_link.rs) | [Request parsing](../../mcu/crates/miio-device/src/line.rs), [poll response](../../mcu/crates/miio-device/src/device/receive.rs), [pending reply](../../mcu/crates/miio-device/src/device/downlink.rs), [HostLink::poll_tx](../../mcu/crates/link-service/src/host_link.rs) and its [identity projection](../../mcu/crates/link-service/src/host_link/property_state.rs), [property lookup in `service91_value`](../../mcu/crates/miio-device/src/service91.rs) and [formatting in `write_value`](../../mcu/crates/miio-device/src/wire_value.rs) |
| [Firmware update](../../mcu/apps/purifier/src/runtime/update.rs) | [Slot entry](../../mcu/boards/purifier-boards/src/boot/update_entry.rs) and [in-application receiver](../../mcu/boards/purifier-boards/src/boot/receive.rs). [Update scenarios by receiver](../../sim/cortexsim/tests/update/main.rs) for the [3H slot flag](../../sim/cortexsim/tests/update/slot_flag.rs), [Elite file receiver](../../sim/cortexsim/tests/update/receiver.rs) and the [loader page mark](../../sim/cortexsim/tests/update/page_mark.rs) on 4, 4 Pro and Smartmi |

## Adding a purifier

### Two edits for a build using supported parts

1. Write `mcu/products/purifier/<id>/mod.rs`. Start with a
   [buffered example](../../mcu/products/purifier/mb5/mod.rs) or a
   [register example](../../mcu/products/purifier/rmb1/mod.rs). Reference
   the existing board, loader, motor calibration, radio profile, controls
   and storage. Share common tables [as both 3C revisions do](../../mcu/products/purifier/three_c.rs).
2. Add one [registry row](../../mcu/products/purifier/registry.rs). The
   [selectors](../../mcu/products/purifier/selectors.rs) derive the I/O adapter
   from the declared [board routing](../../mcu/boards/purifier/mod.rs).
   [Build selection](../../mcu/products/purifier/selection.rs) compiles
   only the module named by that row for a firmware target.

The product chooses its schedule once, in `execution`. The
[configuration trial](../../sim/cortexsim/configuration_trial.sh) runs both
schedules with the same buffered hardware. The [build tool](../../mcu/xtask/src/board.rs)
selects the wiring and entry features. The [build script](../../mcu/apps/purifier/build.rs)
checks the bindings before linking. Existing components need no Cargo
manifest edits. From `mcu/` run `cargo xtask inspect --product <id> --explain`
to see the [resolved resource plan](../architecture/resources.md).

### New wiring from supported parts

Write the PCB schematic and add one row to
[the physical assembly list](../../mcu/boards/purifier/mod.rs). Declare
its `wiring-<key>` feature in [purifier-profiles](../../mcu/products/purifier/Cargo.toml).
[Registration](../../mcu/boards/purifier/registration.rs) generates the module
and export for both adapters and the typed selector for HAL peripherals.
The [host fixtures](../../mcu/boards/purifier-boards/src/fixtures.rs)
only name examples for tests. The register adapter binds the selected
product [directly](../../mcu/apps/purifier/src/numeric.rs).
[xtask](../../mcu/xtask/src/board.rs) selects that feature directly and
derives the adapter, processor map and clock source from the board.
A second product on the same board shares these declarations.

### Build and simulate every registered purifier

Run `cargo xtask catalogue` from `mcu/` to see each selector, I/O adapter,
Arm target and release ELF path. The [command](../../mcu/xtask/src/catalogue.rs)
reads the same registry as the [build loop and ELF upload](../../.github/workflows/rust.yml),
the [unsigned artifact collector](../../mcu/xtask/src/artifacts.rs) and the
[CortexSim matrix](../../.github/workflows/cortexsim.yml). A new selector
automatically gets its own build, debug ELF, packed scenarios and register
probe. Supply independent [wiring](../../sim/cortexsim/wiring_reference.rs)
and [register expectations](../../sim/cortexsim/examples/check_elf/) for the new selector.
For local loops use `cargo xtask catalogue --selectors` or restrict the
list to one adapter with `--adapter polled` or `--adapter buffered`.

The simulator job adds `--comparison ../sim/comparison/purifiers.txt`.
A selector without an authorized reference still runs its firmware tests.
The job reports the missing UART comparison separately. The
[comparison inventory test](../../sim/comparison/purifiers/source.rs) checks
the pins against the independently registered cases.

### Independent checks and distribution

| When | Files to review |
| --- | --- |
| Test a new selector | Set up the [expected assembly](../../sim/cortexsim/tests/harness/profile.rs) and [image](../../sim/cortexsim/tests/harness/image.rs) independently so a wrong wiring declaration can fail a test. Review [register expectations](../../sim/cortexsim/examples/check_elf.rs), the [function matrix](../../sim/cortexsim/tests/functions/model_expectations.md), [scenarios](../../mcu/xtask/src/sim.rs) and [fault injections](../../sim/cortexsim/defects/). |
| Bind controls and outputs | Verify the [settings contract](../../mcu/apps/purifier/tests/miio.rs) and [output profile](../../mcu/products/purifier/outputs.rs) against the [runtime binding](../../mcu/apps/purifier/src/model.rs). An EEPROM layout owns the stored words. A speed calibration cannot grant access to a counter. |
| Add an authorized OEM reference | Verify the exact [transfer selector](../../sim/comparison/purifiers/main.rs), [reference digest](../../sim/comparison/purifiers.txt) and [independent expectations](../../sim/comparison/purifiers/profiles.rs). |
| Qualify for installation | [Package kinds](../../mcu/xtask/src/package.rs), [physical runs](../validation/units.md) and [release eligibility](../../mcu/xtask/src/release.rs) require separate evidence and approval. Registration never enables distribution. |

For a new design, verify the [clock and pins](../../mcu/boards/purifier/),
[initial output levels](../../mcu/boards/purifier-boards/src/init.rs),
[peripheral drivers](../../mcu/boards/purifier-boards/src/drivers/),
[boot path](../../mcu/boards/purifier-boards/src/boot/) and [register expectations](../../sim/cortexsim/examples/check_elf.rs).
Review the [motor profile](../../mcu/products/purifier/motor.rs),
[settings codec](../../mcu/crates/purifier-storage/src/layout.rs) and
[panel](../../mcu/crates/ui/src/panel/product.rs) against board evidence.
Confirm the exact transfer selector in CortexSim before adding an
[OEM comparison](../../sim/comparison/README.md). Record [physical results](../validation/units.md)
separately before reviewing [release eligibility](../firmware/signing.md#release-eligibility).
