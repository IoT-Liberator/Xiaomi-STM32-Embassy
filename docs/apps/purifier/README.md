# Controller profiles and shared drivers

[Product declarations and boards](../../products/purifier/README.md) · [Drivers](../../drivers/README.md) · [Radio profiles](../../protocols/miio/README.md)

[One application](../../../mcu/apps/purifier/src/lib.rs) uses the same
[controller](../../../mcu/crates/purifier-core/src/controller.rs),
[requests](../../../mcu/crates/purifier-core/src/settings.rs) and
[speed profile type](../../../mcu/crates/purifier-core/src/profile.rs) for all
seven purifiers. All eight profiles follow the same [order of operations](../../../mcu/crates/purifier-runtime/src/pass.rs)
and [control cycle](../../../mcu/crates/purifier-runtime/src/cycle.rs).
Each OLED product selects its board, wire profile and loader at build time.
[Startup](../../../mcu/apps/purifier/src/runtime/ports.rs)
takes the same [ports](../../../mcu/boards/purifier-boards/src/resources/mod.rs)
on the five OLED controllers. Separate tasks own the motor, display,
particle receiver, [climate sensor](../../drivers/sensors/climate.md#polling-and-recovery),
[reader](../../drivers/storage/rfid.md), [settings writes](../../drivers/storage/eeprom.md) and panel
inputs. The [settings backend](../../../mcu/apps/purifier/src/storage/settings.rs)
resolves auxiliary controls and gas history before the first host poll when
the layout supplies those records. Otherwise the control task can accept
commands during restoration. Motor demand waits for settings to resolve.
The five OLED builds use the same [fan driver](../../../mcu/boards/purifier-boards/src/drivers/fan/),
motor loop, watchdog policy and settings writer.
Each has one image, and the [simulation](../../../sim/cortexsim/README.md) runs its file.

| Product | Model suffix | Embassy peripheral definitions and time driver | Favorite levels | Manual | Local gas hardware |
| --- | --- | --- | ---: | --- | --- |
| [3H](../../boards/purifier/ac-m6-b01.md) | mb3 | STM32F412RE, TIM2 | 15 | 1–3 | None |
| [Elite](../../boards/purifier/meb1-board.md) | meb1 | STM32F412RE, TIM5 | 15 | 1–3 | Optional I²C probe, population unconfirmed |
| [4](../../boards/purifier/mb5-board.md) | mb5 | STM32F103RC, TIM5 | 12 | 1–3 | None |
| [4 Pro](../../boards/purifier/ac-m15-sc-b01.md) | vb4 | STM32F103RC, TIM5 | 12 | 1–3 | None |
| [Smartmi](../../boards/purifier/za1-board.md) | za1 | STM32F103RE, TIM5 | 15 | absent | SGP30 family expected |

All five use PM2.5 and a fresh coarse index when available. They accept
[external TVOC in ppb](../../protocols/service-91/external-air.md) through an opted-in companion.
With a compatible gas sensor, [local TVOC](../../drivers/sensors/climate.md)
can raise the same Auto floor without a radio.
The local index and native concentration use separate curves.

The last three builds use STM32F103 peripheral descriptions on a Cortex-M4F
target. The [clock and bus resolver](../../../mcu/crates/bus-config/src/)
derives the SPI, UART and I²C settings. The
[board adapter](../../../mcu/boards/purifier-boards/PORTS.md) applies them. In particular
the HAL's internal clock table retains the bootstrap rate on 4 Pro and Smartmi.
A peripheral added to either port must use the effective frequencies.

## Segment display controllers

`Appliance::with_segments` binds the [segment key policy](../../../mcu/apps/purifier/src/segment_keys.rs),
[display](../../../mcu/apps/purifier/src/segment_display.rs) and
[MIoT telemetry](../../../mcu/apps/purifier/src/miio/numeric/telemetry.rs) for the 3C and 4 Lite.
The [polling loop](../../../mcu/apps/purifier/src/runtime/cooperative/mod.rs) runs
the [packed application](../../firmware/image-formats.md) on a simulated STM32F030C8.
All three profiles start off. The display shows local values even when
an [external sensor](../../protocols/service-91/external-air.md) determines the fan request.

| Product | Board | Favorite | Keys | Child lock |
| --- | --- | --- | --- | --- |
| [3C](../../boards/purifier/mb4-board.md) | `mb4` | 300–2,200 RPM at `9:3` | Power/Mode and Brightness | Volatile |
| [3C](../../boards/purifier/mb4a-board.md) | `mb4a` | 300–2,200 RPM at `9:3` | Power and Mode/Lock | Volatile |
| [4 Lite](../../boards/purifier/rmb1-board.md) | `rmb1` | Levels 0–14 at `9:11` | Power and Mode/Wake | Restored with valid preferences |

### Service 91 on the segment panels

Read `91:1` to negotiate reports. With curves ready and no particle fields,
`91:2` returns 3906. See the [capability table](../../protocols/service-91/README.md#capability-bits)
for what each bit enables. The [radio tests](../../../mcu/apps/purifier/tests/segmented/properties.rs)
check that mask. The [CortexSim exchange](../../../sim/cortexsim/tests/segmented/air.rs)
checks 3922 once an H43 sensor supplies its serial number.

See the [segment property table](../../protocols/service-91/README.md#segment-panel-profiles)
for the full exchange.

- [Faults](../../../mcu/crates/link-service/src/modes_and_faults.rs) at `91:3`
  include latched stall (bit 1), stale particles (2), stale climate on
  4 Lite (3) and settings memory (5). With no retries, bit 0 stays clear.
  Last stop (`91:7`) reports only the [reset cause](../../../mcu/apps/purifier/src/runtime/cooperative/boot.rs).
- [Identify](controls.md#3c-and-4-lite) at `91:21` flashes three dashes
  and plays one tone. The [curve controls](auto-curve.md) at `91:30–33`
  tune Auto and Sleep. None of these boards has the three Manual levels.
- Request `91:50` on its own. Each [private session](../../../mcu/apps/purifier/src/miio/numeric/air.rs)
  accepts three external sources. The control policy is version 2.

The simulator models flash size without establishing a unique controller
ID, so `91:6` is unavailable. These panels also omit the pairing display
(`91:20`), [diagnostic capture](../../protocols/service-91/particle-diagnostics.md) (`91:40–46`) and
source pages (`91:59`).

### Startup and filter accounting

The [settings reader](../../../mcu/crates/purifier-storage/src/sparse.rs)
checks two reads before applying preferences. An accepted operator input
during startup takes precedence for that field. Other verified preferences
are restored in the same pass. The [filter record](../../../mcu/crates/purifier-storage/src/sparse/filter.rs)
is checked separately. Both families count wear from applied drive and
local air quality. [Reporting](../../../mcu/apps/purifier/src/filter/numeric_usage.rs)
uses whole hours on 3C and whole days on 4 Lite. See the [storage scenarios](../../../sim/cortexsim/tests/segmented/storage.rs)
for invalid records, reset and readback.

## Shared control and board differences

| Component | Shared behavior | Board-specific decisions |
| --- | --- | --- |
| [Control loop](../../../mcu/crates/purifier-runtime/src/lib.rs) | Time, fresh readings, mode requests, inhibits and settings handover | Curves and supervision use nominal RPM at 1 RPM resolution. Timer and wire adapters apply the board and protocol conversions. |
| [Speed profiles](../../products/purifier/README.md) | Auto bands, Favorite levels, optional Manual speeds and [AutoCurve](auto-curve.md) active at boot. Every board uses a fresh coarse index when available. | 3H can restore calibrated tables. Only Elite and 4 Pro have the original coarse property at 3:8. |
| [Motor supervision](motor-supervision.md) | Limits, minimum change interval and stall detection | [Pin routing, timers and contacts](../../drivers/motors/contacts-and-feedback.md) vary by board. OLED profiles retry twice. Segment profiles latch on the first stall. |
| [Sensor services](../../drivers/sensors/particles.md) | The shared particle driver validates frames, identifies H43 and manages recovery. The [sensor primitives](../../../mcu/crates/purifier-sensors/src/) include Sensirion checksums and filter accounting. | [Product adapters](../../../mcu/crates/product-inputs/src/) and board wiring determine I/O and how a sample reaches each consumer. |
| [EEPROM storage](../../../mcu/crates/purifier-storage/src/) | Checked reads, field updates and write verification | [OLED maps](../../../mcu/crates/purifier-storage/src/layout/) and [segment records](../../../mcu/crates/purifier-storage/src/sparse.rs) define addresses, widths and write permissions. |
| [Panel](controls.md) | Keys and host commands submit requests to the controller. | The [OLED renderer](../../../mcu/crates/ui/PANEL.md) uses a 6,144-byte framebuffer. The [segment renderer](../../../mcu/apps/purifier/src/segment_display.rs) builds a 14-byte digit image. |
| [MIIO](../../protocols/miio/README.md) | Session handling, a controller paired with the right wire profile and [negotiated extensions](../../protocols/service-91/README.md#applicability) | Identity, property addresses, units and optional sensors differ. |
| [Build and image tools](../../development/build-targets.md) | One board and one memory map per Cargo invocation | [Update entry](../../firmware/update-entry.md) uses the 3H flag, a page mark on 4, 4 Pro and Smartmi, or Elite's in-application receiver. The 3C and 4 Lite refuse updates. |

## Model behavior

* The same `2:4 = 1, 2:5 = 3` batch selects Manual level 1 on 3H, Sleep
  with preset 3 on Elite and Manual level 3 on 4 and 4 Pro, and produces two errors on Smartmi.
  The two 4 Pro Favorite addresses share one controller field. Reports compare
  the fields actually offered by each product. A Smartmi tach reading above
  3,000 RPM is unavailable. A unitless coarse index never becomes PM10 mass.
* [Sensor input](../../../mcu/crates/product-inputs/src) separates the secondary
  H44 word from the PM2.5 measurement. In the [Elite replay](../../../mcu/apps/purifier/tests/replay.rs), changing byte 29
  from 0 to 1 with PM2.5 fixed at 20 changes the secondary index from 8 to 39 and the coarse floor from band 0 to 4. The
  4 Pro chooses the higher band across 36 combinations. [Auto](auto-curve.md) combines the continuous PM2.5 response with a fresh coarse floor.
* The 4 and 4 Pro start at their lowest speed for 500 ms. A missing
  [filter tag](../../drivers/storage/rfid.md#elite-4-4-pro-and-smartmi) still triggers diagnostics.
  Index 6 means 1,450 RPM on 4 and 1,280 on 4 Pro. An open contact switches
  the unit off, and closing it does not switch it on. The lower door alone
  drives property `9:6` and event `9:3`. The top grille sends event `9:4` and
  also takes the second motor output low until the next power-on. Switching on
  with an open contact answers `2 1 1`.
* The 4 and 4 Pro [schedule](../../../mcu/apps/purifier/src/air_control.rs)
  continuous particle readings while running with nonzero display brightness.
  With brightness set to zero the sensor wakes for 8 s after 120 s asleep.
  With the unit off it wakes for 8 s after 600 s asleep. The factory radio
  can retain the previous PM2.5 value between wakes. [Auto inputs](../../drivers/sensors/particles.md#frame-and-freshness)
  still expire after 5 s. Two wakes
  in a row without a frame drop it and report fault 1. The original firmware of
  the 4 Pro reports it at the third, that of the 4 never does.
* The particle sensor of Elite and Smartmi runs with the unit, on Smartmi 2 s
  longer. After waking, the controller can [retain a previous sample](../../drivers/sensors/particles.md#frame-and-freshness)
  for 14 s. When that interval ends, silence is measured from the last
  real frame. A reading already 5 s old expires immediately.
* Elite, 4, 4 Pro and Smartmi cancel the power request on an opening edge.
  [3H](../../drivers/motors/contacts-and-feedback.md#3h) stops the timer
  immediately and cancels an interrupted run after 250 ms of open samples.
  With a contact open, 4 and 4 Pro refuse the ordinary power command with
  code 1. Elite and Smartmi acknowledge it and stay off.
* The 4 and 4 Pro show the air quality in two lights. All five OLED models have
  [tones](../../drivers/inputs/buzzer.md#physical-outputs).
  On Elite the physical role of the single PA5 contact remains provisional.
* [The shared settings owner](../../../mcu/apps/purifier/src/storage/settings.rs) reads the mapped
  region twice and writes changed fields with separate read-back. The 4
  and 4 Pro expect `smartmi_air_va2`. Elite and Smartmi have no confirmed
  identity marker. Each product selects its [layout](eeprom-layout.md). The [write cursor](../../drivers/storage/eeprom.md#elite-4-4-pro-and-smartmi)
  advances even when verification fails. Smartmi stores gesture
  enable at `0x45` and checkpoints its 24-byte TVOC state at `0x2e0` on
  power-off. Its child lock is volatile.
* The shared [wear policy](filter-life.md) combines applied motor drive
  with fresh local air quality. Elite, 4, 4 Pro and Smartmi take the
  starting filter usage from the tag. The alternate
  Elite reader with FIFO `0x09` is unavailable.
* [Ionizer, plasma and UV](../../protocols/miio/properties.md#ionizer-plasma-and-uv) run with the fan.
  All five OLED models show air quality with [lights](../../protocols/miio/properties.md#lights)
  and share the [UI](oled.md) with product-specific artwork and key layouts.
* All five OLED models use a [hardware deadline](motor-deadlines.md) that
  gates the fan clock even with interrupts masked. After a latched fault,
  [restart](fault-stop.md#after-a-stop-on-the-five-oled-profiles) requires
  panel confirmation or a power cycle. Elite, 4, 4 Pro and Smartmi also
  accept a local power-on gesture.
  The simulations leave physical qualification open for interrupt masking,
  power stages, fan feedback, sensor calibration, filter hardware and clock stability.
* All seven purifiers accept [H42, H43 and H44](../../drivers/sensors/particles.md).
  The same frame and calibration yield the same local particle values
  on every board. Auto uses the fresh channels supplied by that frame.
  Model-specific PM encodings apply only to the radio view.
  The segment panels expose a [segment subset of service 91](../../protocols/service-91/README.md#segment-panel-profiles)
  in simulation.

## Verification by model

The [table of unit runs](../../validation/units.md) says what has run where. The 3H application
has run on a physical AC-M6-B01 with both the original ESP32 and the companion
firmware. The original bootloader has installed
the Rust application and restored v17 on a 3H. These observations refer
to the tested units and builds. The [4 Pro](../../boards/purifier/ac-m15-sc-b01.md#verification)
also ran the Rust firmware and returned to the original firmware.
These observations do not establish that every
combination of board, firmware and bootloader works.

The five OLED boards have [register-level tests](../../../mcu/boards/purifier-boards/PORTS.md).
All eight profiles have [simulation tests](../../../sim/cortexsim/README.md)
that run the [packed file](../../firmware/image-formats.md).
The scenarios use a scripted MIIO host. The [paired tests](../../simulation/paired-controllers.md)
of the [ESP32 companion](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter)
run all five OLED controllers and an update on the 3H.

For current build sizes use `cargo xtask size --board <selector>` from
`mcu/`. See [local validation](../../validation/README.md) for the commands
and [simulation limits](../../simulation/README.md) for what each emulator observes.
