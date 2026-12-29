# Controller profiles and shared drivers

[One application](../mcu/apps/purifier/src/lib.rs) uses the same
[controller](../mcu/crates/purifier-core/src/controller.rs),
[requests](../mcu/crates/purifier-core/src/settings.rs) and
[speed profile type](../mcu/crates/purifier-core/src/profile.rs) for all
seven purifiers. The five OLED builds select a board, its wire profile and
image layout at build time. [Startup](../mcu/apps/purifier/src/runtime/ports.rs)
takes the same [ports](../mcu/boards/purifier-boards/src/resources/mod.rs)
on the five OLED controllers. Separate tasks own the motor, display,
particle receiver, [climate sensor](DRIVER_TH.md#polling-and-recovery),
[reader](DRIVER_RFID.md), [settings writes](DRIVER_EEPROM.md) and panel
inputs. The 3H accepts commands during its full EEPROM read. Elite, 4,
4 Pro and Smartmi finish reading a prefix before the
[control task](../mcu/apps/purifier/src/runtime/control.rs) accepts commands.
The five OLED builds use the same [fan driver](../mcu/boards/purifier-boards/src/drivers/fan/),
motor loop, watchdog policy, settings writer and
[control cycle](../mcu/crates/purifier-runtime/src/cycle.rs).
Each has one image, and the [simulation](../sim/cortexsim/README.md) runs its file.

| Product | Model suffix | Embassy peripheral definitions and time driver | Favorite levels | Manual | Local gas hardware |
| --- | --- | --- | ---: | --- | --- |
| [3H](PINMAP_MB3.md) | mb3 | STM32F412RE, TIM2 | 15 | 1–3 | None |
| [Elite](PINMAP_MEB1.md) | meb1 | STM32F412RE, TIM5 | 15 | 1–3 | Optional I²C probe, population unconfirmed |
| [4](PINMAP_MB5.md) | mb5 | STM32F103RC, TIM5 | 12 | 1–3 | None |
| [4 Pro](PINMAP_VB4.md) | vb4 | STM32F103RC, TIM5 | 12 | 1–3 | None |
| [Smartmi](PINMAP_ZA1.md) | za1 | STM32F103RE, TIM5 | 15 | absent | SGP30 family expected |

All five use PM2.5 and a fresh coarse index when available. They accept
[external TVOC in ppb](EXTERNAL_AIR.md) through an opted-in companion.
[Local TVOC](DRIVER_TH.md) can raise the same Auto floor without a radio.
The local index and native concentration use separate curves.

The last three builds use STM32F103 peripheral descriptions on a Cortex-M4F
target. The [board adapter](../mcu/boards/purifier-boards/PORTS.md) owns
GD32 clock programming, UART division, SPI rate and I²C timing. In particular
the HAL's internal clock table retains the bootstrap rate on 4 Pro and Smartmi.
A peripheral added to either port must use the effective frequencies.

### Segment display controllers

`Appliance::with_segments` binds the [segment key policy](../mcu/apps/purifier/src/segment_keys.rs),
[display](../mcu/apps/purifier/src/segment_display.rs) and
[MIoT telemetry](../mcu/apps/purifier/src/miot/telemetry.rs) for the 3C and 4 Lite.
The [polling adapter](../mcu/apps/purifier/src/runtime/segments/mod.rs) attaches
the passive board profile to the STM32F0 Cortex-M0 peripheral model. These
boards run [packed applications](IMAGE_FORMAT.md) with [verified settings records](../mcu/crates/purifier-storage/src/segmented.rs).

| Product | Board | Favorite | Manual | Auto input |
| --- | --- | --- | --- | --- |
| [3C](PINMAP_MB4.md) | `mb4` | Direct RPM | Absent | PM2.5 and optional coarse index |
| [3C](PINMAP_MB4A.md) | `mb4a` | Direct RPM | Absent | PM2.5 and optional coarse index |
| [4 Lite](PINMAP_RMB1.md) | `rmb1` | Fifteen levels | Absent | PM2.5 and optional coarse index |

## Shared control and board differences

| Component | Shared behavior | Board-specific decisions |
| --- | --- | --- |
| [Control loop](../mcu/crates/purifier-runtime/src/lib.rs) | Time, fresh readings, mode requests, inhibits and settings handover | The cycle requests RPM. The 3H clock uses whole Hz. |
| [Speed profiles](../mcu/crates/profiles/src/lib.rs) | Auto bands, Favorite levels, optional Manual speeds and [AutoCurve](AUTO_CURVE.md) active at boot. Every board uses a fresh coarse index when available. | 3H can restore calibrated tables. Only Elite and 4 Pro have the original coarse property at 3:8. |
| [Motor supervision](SUPERVISOR.md) | Limits, minimum change interval, stall detection and retries | [Pin routing, timer encoding, contacts and deadlines](DRIVERS_DOOR_FAN.md) |
| [Sensor services](DRIVER_PMS.md) | The shared particle driver validates frames, identifies H43 and manages recovery. The [sensor primitives](../mcu/crates/purifier-sensors/src/) include Sensirion checksums and filter accounting. | [Product adapters](../mcu/crates/product-inputs/src/) and board wiring determine I/O and how a sample reaches each consumer. |
| [EEPROM storage](../mcu/crates/purifier-storage/src/) | Verified reads, field updates and write verification | [Layout maps](../mcu/crates/purifier-storage/src/layout/) define slot addresses, widths and write permissions for the five boards. |
| [Panel](../mcu/crates/ui/PANEL.md) | Rendering, one 6,144-byte framebuffer, brightness and overlays | OLED commands, key roles, gestures, buzzer and indicator wiring vary. See the [display gallery](UI_GALLERY.md). |
| [MIIO](LINK_SERVICE.md) | Session handling, a controller paired with the right wire profile and [negotiated extensions](MIIO_EXTENSIONS.md#applicability) | Identity, property addresses, units and optional sensors differ. |
| [Build and image tools](BUILD_TARGETS.md) | One board and one memory map per Cargo invocation | [Update entry](UPDATE_ENTRY.md) uses the 3H flag, a page mark on 4, 4 Pro and Smartmi, or Elite's in-application receiver. |

## Model behavior

* The same `2:4 = 1, 2:5 = 3` batch selects Manual level 1 on 3H, Sleep
  with preset 3 on Elite and Manual level 3 on 4 and 4 Pro, and produces two errors on Smartmi.
  The two 4 Pro Favorite addresses share one controller field. Reports compare
  the fields actually offered by each product. A Smartmi tach reading above
  3,000 RPM is unavailable. A unitless coarse index never becomes PM10 mass.
* [Sensor input](../mcu/crates/product-inputs/src) separates the secondary
  H44 word from the PM2.5 measurement. In the [Elite replay](../mcu/apps/purifier/tests/replay.rs), changing byte 29
  from 0 to 1 with PM2.5 fixed at 20 changes the secondary index from 8 to 39 and the coarse floor from band 0 to 4. The
  4 Pro chooses the higher band across 36 combinations. [Auto](AUTO_CURVE.md) combines the continuous PM2.5 response with a fresh coarse floor.
* The 4 and 4 Pro start at their lowest speed for 500 ms. A missing
  [filter tag](DRIVER_RFID.md#elite-4-4-pro-and-smartmi) still triggers diagnostics.
  Index 6 means 1,450 RPM on 4 and 1,280 on 4 Pro. An open contact switches
  the unit off, and closing it does not switch it on. The lower door alone
  drives property `9:6` and event `9:3`. The top grille sends event `9:4` and
  also takes the second motor output low until the next power-on. Switching on
  with an open contact answers `2 1 1`.
* The particle sensor of the 4 and 4 Pro runs while the unit is on and its
  display lit. With a dark display it wakes for 8 s after every 120 s, switched
  off for 8 s after every 600 s. The last reading stands in between. Two wakes
  in a row without a frame drop it and report fault 1. The original firmware of
  the 4 Pro reports it at the third, that of the 4 never does.
* The particle sensor of Elite and Smartmi runs with the unit, on Smartmi 2 s
  longer. After waking, the controller can [retain a previous sample](DRIVER_PMS.md#frame-and-freshness)
  for 14 s. When that interval ends, silence is measured from the last
  real frame. A reading already 5 s old expires immediately.
* An open door or lid switches the unit off on all four. Power on while it is open
  is refused with code 1 on 4 and 4 Pro. Elite and Smartmi accept it and stay off.
* The 4 and 4 Pro show the air quality in two lights. All four have
  [tones](DRIVER_BUZZER.md#elite-4-4-pro-and-smartmi).
  On Elite the physical role of the single PA5 contact remains provisional.
* [PrefixSettings](../mcu/apps/purifier/src/storage/settings/prefix.rs) reads the mapped
  prefix twice and writes changed fields with separate read-back. The 4
  family expects `smartmi_air_va2`. Elite and Smartmi have no confirmed
  identity marker. Board selection determines the layout. The [write cursor](DRIVER_EEPROM.md#elite-4-4-pro-and-smartmi)
  advances even when verification fails. Smartmi stores gesture
  enable at `0x45` and checkpoints its 24-byte TVOC state at `0x2e0` on
  power-off. Its child lock is volatile.
* The shared [wear policy](FILTER_LIFE.md) combines applied motor drive
  with fresh local air quality. Elite, 4, 4 Pro and Smartmi take the
  starting filter usage from the tag. The alternate
  Elite reader with FIFO `0x09` is unavailable.
* [Ionizer, plasma and UV](MIIO_PARITY.md#ionizer-plasma-and-uv) run with the fan.
  All four show the air in their [lights](MIIO_PARITY.md#lights). The [UI](UI_OLED.md) is shared,
  with pictures of each unit and local button policies.
* All four have an independent [deadline interrupt](SUPERVISOR_DEADLINE.md) and the
  [restart rule](FAULT_STOP.md#after-a-stop-on-the-five-oled-profiles) of the 3H.
  Masked interrupts, power stages, real fan feedback, sensor calibration,
  filter hardware and physical clock stability remain unqualified.
* All seven purifiers accept [H42, H43 and H44](DRIVER_PMS.md).
  The same frame and calibration yield the same local particle values
  on every board. Auto uses the fresh channels supplied by that frame.
  Model-specific PM encodings apply only to the radio view.
  The segment panels expose a [segment subset of service 91](MIIO_EXTENSIONS.md#segment-panel-profiles)
  in simulation.

## Verification by model

The [table of unit runs](UNITS.md) says what has run where. The 3H application
has run on a physical AC-M6-B01 with both the original ESP32 and the companion
firmware. The original bootloader has installed
the Rust application and restored v17 on a 3H. These observations refer
to the tested units and builds. The [4 Pro](PINMAP_VB4.md#verification)
also ran the Rust firmware and returned to the original firmware.
These observations do not establish that every
combination of board, firmware and bootloader works.

All five boards have [register-level tests](../mcu/boards/purifier-boards/PORTS.md)
and [simulation tests](../sim/cortexsim/README.md). The latter run the [packed file](IMAGE_FORMAT.md).
The scenarios use a scripted MIIO host. The [paired tests](END_TO_END_SIMULATION.md)
of the [ESP32 companion](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter)
run all five controllers, and an update on the 3H.

For current build sizes use `cargo xtask size --board <selector>` from
`mcu/`. See [local validation](LOCAL_VALIDATION.md) for the commands
and [simulation limits](SIMULATION.md) for what each emulator observes.
