# Changelog

## 0.9.4 (25 December 2026)

For 3H and 4 Pro. Two 3H and one 4 Pro run it, [this was seen there](docs/UNITS.md). Elite,
4 and Smartmi ran in the simulator only, and there is no file for them.

Coming from 0.9.1, with [0.9.3](#093) included:

- The display has a new design, the same on all models.
- Auto, PM2.5, filter life and lights follow the original firmware more closely.
- After a fault the unit starts again by itself, twice. The third time it stays stopped until
  it is unplugged.
- A blocked sensor bus no longer costs temperature, humidity and settings.
- The 4 Pro can be updated and taken back to its original firmware.

In detail:

- **All models**: the simulator runs [the file that goes onto a unit](docs/BUILD_TARGETS.md#outputs).
  There is one build per board. A release carries only files that
  [ran on a real unit](docs/UNITS.md).
- **All models**: [one table of functions](docs/FUNCTIONS.md), checked by the simulation.
- **Elite, 4, 4 Pro and Smartmi**: PM1.0, PM10, the sensor's fan and serial number,
  the running program and the controller ID on [service 91](docs/MIIO_EXTENSIONS.md#3-service-91-properties),
  as on the 3H. `91:3` reports the settings memory.
- **All models**: [AutoCurve](docs/AUTO_CURVE.md) in use, from the first parameters the
  host writes. Until then Auto and Sleep keep the original steps.
- **All models**: `91:14` names the kind of particle sensor and `91:5` the commit.
- **4 and 4 Pro**: a Cubic particle sensor is identified and its calibration taken out.
- **Elite, 4 and 4 Pro**: the [ionizer, the plasma stage and the UV lamp](docs/MIIO_PARITY.md#ionizer-plasma-and-uv)
  run with the fan and go off at once at an open door.
- **Elite and Smartmi**: the particle sensor is switched on, and the filter life comes
  from the filter's tag. An open door switches the unit off for good.
- **Elite, 4, 4 Pro and Smartmi**: after the final motor fault the particle sensor and the
  lights go off.
- **Elite and Smartmi**: the [air-quality light and the light behind the keys](docs/MIIO_PARITY.md#lights).
- **Elite**: the motor has its supply before the clock. The plasma stage stays off
  in Sleep until it is switched on there.
- **3H and 4**: Auto [ends a change one step early](docs/AUTO_CURVE.md#3h-and-4-near-a-limit)
  near a limit and looks at the air every ten seconds, as the originals.
- **3H**: PM2.5 of an H42 sensor is [converted](docs/DRIVER_PMS.md#h42-calibration) as on the
  original. A raw 300 reads 215 µg/m³.
- **3H**: Auto runs at 165 Hz from 21 to 35 µg/m³, as the original.
- **4 and 4 Pro**: Auto runs its highest speed from 150 µg/m³, not from 151.
- **All models**: a [blocked sensor bus](docs/DRIVER_I2C.md) is freed, also at the start, and
  a read ends safely however late the software is. On one 4 Pro with 0.9.3 temperature and
  humidity went away in normal running and did not come back. The simulator shows the same
  with a blocked bus. After the update to this version the same sensor answers again, so it
  is not broken. What blocked the bus is not known.
- **Elite, 4 and Smartmi**: [tones](docs/DRIVER_BUZZER.md#elite-4-4-pro-and-smartmi).
- **Elite, 4, 4 Pro and Smartmi**: the host sets the used filter hours. On 4, 4 Pro and
  Smartmi cleaned air and mean PM2.5 are counted.
- **Elite, 4, 4 Pro and Smartmi**: [two keys held](docs/PANEL_INPUT.md#two-keys) ask for
  pairing or reset the unit.
- **All models**: after a fault or a hang the controller [starts again](docs/FAULT_STOP.md#after-a-stop-on-all-five)
  in the saved mode. The third time without ten good minutes in between it stays
  stopped until a power cycle. `91:7` tells how the last run ended.
- **Elite, 4, 4 Pro and Smartmi**: a main loop that is 150 ms late stops the fan and
  starts the controller again. On 4 Pro the fan stayed off until a power cycle.
- **4 and Smartmi**: an update offer and three failed starts
  [hand over to the original loader](docs/UPDATE_ENTRY.md#4-4-pro-and-smartmi), as on 4 Pro.
- **Elite**: it [takes a new application itself](docs/UPDATE_ENTRY.md#elite) by XMODEM
  and leaves it for the loader as the original does.
- **3H**: the network reset at the keys goes only to a host known to be an original one.
- **3H**: a counter in a memory that was never written counts.
- **3H**: a panic is logged without its text and place. They put source paths of the machine
  that built the file into it, and took 17 KB.

## 0.9.3

- **Display**: one [new design](docs/UI_GALLERY.md) for all five models. PM2.5 is
  larger, a bar shows PM10 on the 4 Pro and Elite and TVOC on Smartmi, and icons
  show the functions that are on. Alerts for the fan, door, cover and filter are
  pictures of the unit. A power-on at the unit shows the filter.
- **Elite, 4 and 4 Pro**: a held key shows the ring of its action.
- **3H**: a particle sensor exchanged while running is noticed. The serial number
  and calibration of the old one are dropped, a Cubic sensor is identified.
- **Elite**: a held key counts as held. The controller signals each change once,
  and every key looked like a very short tap.
- **4 and 4 Pro**: the particle sensor is switched on, an open door
  or lid switches the unit off for good, no mode runs above 600 RPM without a
  readable filter tag, the [filter life](docs/FILTER_LIFE.md#elite-4-4-pro-and-smartmi) comes from
  the tag, and the air-quality light works. The tag's identity is on service 12,
  the favorite speed on `9:2`, and `2:5` names the band of the requested speed.
  `9:8`, `9:10`, `11:3`, `11:4` and on 4 Pro `9:12` answer as on the original.
  A manual level selects Manual.
- **Elite, 4 and 4 Pro**: with an original Wi-Fi processor the brightness key, held
  for 7 s, [resets the network](docs/PANEL_INPUT.md#elite-4-and-4-pro).
- **4 Pro**: a start of the controller no longer takes the Wi-Fi module down.
- **4 Pro**: after a fault or a hang the application [starts again](docs/FAULT_STOP.md#after-a-stop-on-all-five)
  in the saved mode. The third one without ten good minutes in between stays
  stopped until a power cycle.
- **All models**: [`91:7`](docs/MIIO_EXTENSIONS.md#last-stop) tells how the previous run
  of the controller ended.
- **Elite, 4, 4 Pro and Smartmi**: the waits for the display and for the host line
  have a limit.
- **4 Pro**: [tones](docs/DRIVER_BUZZER.md#elite-4-4-pro-and-smartmi) and a 3 s watchdog. It
  [hands over to the original loader](docs/UPDATE_ENTRY.md#4-4-pro-and-smartmi) for an update.
  Installed on [one unit](docs/UNITS.md).

## 0.9.1

- The [0.9.1 release](https://github.com/IoT-Liberator/Xiaomi-STM32-Embassy/releases/tag/v0.9.1) includes the signed 3H controller application and its public verification key. The 3H slot keeps the original bootloader layout.

- Elite, 4, 4 Pro and Smartmi [simulator transfers](docs/IMAGE_FORMAT.md#signed-simulator-transfers)
  support detached ECDSA signatures. The host checks both the selected model
  and the payload, including the distinct 4 and 4 Pro images.
- Renode boots the verified bytes and checks the default version responses
  `0.9.1+00000000` on property `91:5` and `0901` on `mcu_version`.
- [Matter OTA containers for Renode](docs/IMAGE_FORMAT.md#matter-ota-containers-for-the-simulator)
  carry the signed manifests and the unchanged model-specific transfers.
  Their test IDs and application format are reserved for the simulator.
- Physical OTA installation on these four controllers remains unsupported.
  Their transfer layouts and the 3H slot format are unchanged.

## 0.9.0

This release covers five air purifier controllers. The [board comparison](docs/PURIFIER_PROFILES.md)
describes the differences in sensor inputs, fan speeds, display and storage.

- **Mi Air Purifier 3H** (`mb3`) retains the original bootloader and its 512-byte
  slot header. Earlier 3H builds have run on a physical AC-M6-B01. The release
  tests use the host toolchain and simulation.
- **Elite** (`meb1`), **4** (`mb5`), **4 Pro** (`vb4`) and **Smartmi** (`za1`)
  are emulator targets only. Each has a separate firmware build and Renode
  platform. The tests boot both the ELF and the payload from a verified
  simulator transfer. Hardware installation is unsupported.
- The [MIIO capability table](docs/MIIO_EXTENSIONS.md#applicability) lists
  availability per board. A companion can query service 91 before enabling
  optional features.
- The Rust workspace uses version `0.9.0`. Builds with the default build number
  report `0.9.0+00000000` through property `91:5` and `0900` through
  `mcu_version`. The latter contains two digits each for minor and patch.
  The wire format and [image layouts](docs/IMAGE_FORMAT.md) are unchanged.

See [local validation](docs/LOCAL_VALIDATION.md) for reproducible checks.
Keep simulator transfers, development ELFs and `boot-3h` off physical devices.
