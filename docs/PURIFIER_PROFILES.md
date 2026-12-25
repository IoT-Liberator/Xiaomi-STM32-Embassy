# Controller profiles and shared drivers

Each build selects one board, one product and its image layout. The 3H
application owns its boot protocol and update handoff. The other four
targets share [one application](../mcu/apps/app-purifier/src/main.rs)
and a [host-testable control loop](../mcu/apps/app-purifier/src/lib.rs).
Each has one image, and the [simulation](../sim/cortexsim/README.md) runs its file.

| Product | Model suffix | Embassy peripheral definitions and time driver | Favorite levels | Manual | Auto inputs |
| --- | --- | --- | ---: | --- | --- |
| [3H](PINMAP_AC-M6-B01.md) | mb3 | STM32F412RE, TIM2 | 15 | 1–3 | PM2.5 |
| [Elite](PINMAP_MEB1.md) | meb1 | STM32F412RE, TIM5 | 15 | 1–3 | PM2.5 and coarse index |
| [4](PINMAP_MB5.md) | mb5 | STM32F103RC, TIM5 | 12 | 1–3 | PM2.5 |
| [4 Pro](PINMAP_VB4.md) | vb4 | STM32F103RC, TIM5 | 12 | 1–3 | PM2.5 and coarse index |
| [Smartmi](PINMAP_ZA1.md) | za1 | STM32F103RE, TIM5 | 15 | absent | PM2.5 |

The last three builds use F103 peripheral descriptions on a Cortex-M4F
target. The [board adapter](../mcu/boards/purifier-ports/PORTS.md) owns
GD32 clock programming, UART division, SPI rate and I²C timing. In particular
the HAL's internal clock table retains the bootstrap rate on 4 Pro and Smartmi.
A peripheral added to either port must use the effective frequencies.

## What the applications share

| Component | Shared behavior | Board-specific decisions |
| --- | --- | --- |
| [Control loop](../mcu/crates/purifier-runtime/src/lib.rs) | Time, fresh readings, mode requests, inhibits and settings handover | 3H uses `Cycle` with a clock in Hz. The other targets use `NominalCycle` with RPM. |
| [Speed profiles](../mcu/crates/profiles/src/lib.rs) | Auto bands, Favorite levels and optional Manual speeds | 3H can restore calibrated tables. Its continuous [AutoCurve](AUTO_CURVE.md) requires explicit activation in simulation. |
| [Motor supervision](SUPERVISOR.md) | Limits, minimum change interval, stall detection and retries | [Pin routing, timer encoding, contacts and deadlines](DRIVERS_DOOR_FAN.md) |
| [Sensor services](../mcu/crates/purifier-sensors/src/) | Particle frames, Sensirion checksums, storage interfaces and filter accounting primitives | [Product adapters](../mcu/crates/product-inputs/src/) select the frame fields, compensation and layout. The 3H retains its [v17 EEPROM codec](../mcu/crates/eeprom-3h/src/). |
| [Panel](../mcu/crates/panel-service/README.md) | Rendering, one 6,144-byte framebuffer, brightness and overlays | OLED commands, key roles, gestures, buzzer and indicator wiring vary. See the [display gallery](UI_GALLERY.md). |
| [MIIO](LINK_SERVICE.md) | Session handling, a controller paired with the right wire profile and [negotiated extensions](MIIO_EXTENSIONS.md#applicability) | Identity, property addresses, units and optional sensors differ. |
| [Build and image tools](BUILD_TARGETS.md) | One board and one memory map per Cargo invocation | Only the 3H owns its [boot protocol](STOCK_BOOTLOADER.md), recovery record and update flag. |

## Model behavior

* The same `2:4 = 1, 2:5 = 3` batch selects Manual level 1 on 3H, Sleep
  with preset 3 on Elite, 4 and 4 Pro, and produces two errors on Smartmi.
  The two 4 Pro Favorite addresses share one controller field. Reports compare
  the fields actually offered by each product. A Smartmi tach reading above
  3,000 RPM is unavailable. A unitless coarse index never becomes PM10 mass.
* [Sensor input](../mcu/crates/product-inputs/src) separates the secondary
  H44 word from the PM2.5 measurement. In the [Elite replay](../mcu/apps/app-purifier/tests/replay.rs), changing byte 29
  from 0 to 1 with PM2.5 fixed at 20 changes the secondary index from 8 to 39 and Auto band from 0 to 4. The
  4 Pro chooses the higher band across 36 combinations. The 4 uses a
  provisional falling margin. Its transition timing still needs measurements.
* The 4 and 4 Pro start at their lowest speed for 500 ms. Without a readable
  [filter tag](DRIVER_RFID.md#elite-4-4-pro-and-smartmi) no mode runs faster than 600 RPM.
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
  longer. Silence for 14 s is a fault.
* An open door or lid switches the unit off on all four. Power on while it is open
  is refused with code 1 on 4 and 4 Pro. Elite and Smartmi accept it and stay off.
* The 4 and 4 Pro show the air quality in two lights. All four have
  [tones](DRIVER_BUZZER.md#elite-4-4-pro-and-smartmi).
  On Elite the physical role of the single PA5 contact remains provisional.
* [Storage](../mcu/apps/app-purifier/src/storage.rs) reads the mapped
  prefix twice and writes changed fields with separate read-back. The 4
  family expects `smartmi_air_va2`. Elite and Smartmi have no confirmed
  identity marker. Board selection determines the layout. A persistently
  unreadable write can leave later changes waiting. Smartmi stores gesture
  enable at `0x45` and checkpoints its 24-byte TVOC state at `0x2e0` on
  power-off in the simulator. Its child lock is volatile.
* All four take the [filter life](FILTER_LIFE.md) from the tag. The alternate
  Elite reader with FIFO `0x09` is unavailable.
* [Ionizer, plasma and UV](MIIO_PARITY.md#ionizer-plasma-and-uv) run with the fan.
  All four show the air in their [lights](MIIO_PARITY.md#lights). The [UI](UI_OLED.md) is shared,
  with pictures of each unit and local button policies.
* All four have an independent [deadline interrupt](SUPERVISOR_DEADLINE.md) and the
  [restart rule](FAULT_STOP.md#after-a-stop-on-all-five) of the 3H.
  Masked interrupts, power stages, real fan feedback, sensor calibration,
  filter hardware and physical clock stability remain unqualified.
* [H42 calibration](DRIVER_PMS.md) is deliberately unchanged. Synthetic raw
  values 75 and 300 produce 44 and 160 on the 3H Rust path, and 47 and 215
  with the reference parser and the 4 family H42 conversion. Both sets have regression cases.

## Verification by model

The 3H application has run on a physical AC-M6-B01 with both the original
ESP32 and the companion firmware. The original bootloader has installed
the Rust application and restored v17 on a 3H. These observations refer
to the tested unit and builds. They do not establish that every
combination of board, firmware and bootloader works.

Elite, 4, 4 Pro and Smartmi have [register-level tests](../mcu/boards/purifier-ports/PORTS.md)
and [simulation tests](../sim/cortexsim/tests/products.rs). The latter run the [packed file](IMAGE_FORMAT.md).
The [table of unit runs](UNITS.md) says which file ran on a real 4 Pro.
These four suites use a scripted MIIO host. The [paired update tests](END_TO_END_SIMULATION.md)
with the [ESP32 companion](https://github.com/IoT-Liberator/Xiaomi-ESP32-Matter)
exercise the 3H bootloader path.

For current build sizes use `cargo xtask size --board <selector>` from
`mcu/`. See [local validation](LOCAL_VALIDATION.md) for the commands
and [simulation limits](SIMULATION.md) for what each emulator observes.
