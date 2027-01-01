# Changelog

## 0.9.5

- The [qualified builds](docs/validation/units.md#release-qualification-for-095-1-january-2027)
  cover 3H and 4 Pro. [Update the ESP32 radio first](docs/firmware/installation.md#radio-migration)
  to use the signed MSIG v2 packages.

- All eight purifier profiles share the [control pass](docs/architecture/execution.md).
  The five OLED controllers also share input, display and storage tasks.
  A power request during startup takes effect at the motor only after
  the settings read completes or fails.
- [Filter synchronization](docs/apps/purifier/filter-life.md#synchronizing-the-same-tag)
  preserves the higher wear count for a matching tag. Only an explicit
  adjustment or reset can reduce it.
- [Service 91:62](docs/protocols/service-91/README.md#numeric-domains) describes read
  and write limits separately, including the installed particle sensor.
- Curve telemetry reports the nominal target and ramp command in RPM on
  every profile. [Service 91:56](docs/protocols/service-91/external-air.md)
  reports the distinct winning request before the ramp.
- [MSIG v2 packages](docs/firmware/signing.md) keep distribution metadata
  outside the native transfer. A 3H transfer retains its 512-byte native
  header, length and CRC. The running firmware reports its compiled
  version and build across all profiles.
- Both 3C revisions and 4 Lite build in the [purifier workspace](docs/development/build-targets.md).
  All eight selectors produce complete unsigned application transfers and raw
  vector images in [development artifacts](docs/development/ci.md).
- The three segment profiles use the common [motor supervisor](docs/apps/purifier/motor-supervision.md)
  with a 20 ms SysTick deadline, an independent watchdog and no automatic
  stall retries. [Local keys](docs/apps/purifier/controls.md#3c-and-4-lite) use the
  shared acknowledgement tone.
- [Service 91](docs/apps/purifier/README.md#segment-display-controllers) adds
  three external air sources, Identify, fault and reset reporting, image
  identity and Auto and Sleep tuning on 3C and 4 Lite. All profiles use
  [fixed-point interpolation](mcu/crates/purifier-core/src/curve/gamma.rs)
  for nonlinear curves. The [Custom PM2.5 response](docs/apps/purifier/auto-curve.md#custom-response)
  uses a quintic Bézier curve. All eight profiles expose the
  [activated-carbon setting](docs/protocols/service-91/external-air.md#activated-carbon)
  independently of external source participation.
- 3C and 4 Lite [store filter wear separately from preferences](mcu/crates/purifier-storage/src/sparse.rs).
  Both start with power off. The 4 Lite restores child lock with valid
  settings and unlocks when Mode is held for 7 s. On 3C the lock is volatile.
- [Simulation](docs/simulation/README.md) exercises the packed applications.
  Physical qualification, loader entry and recovery remain open on these boards.
  The release and installer eligibility rules are unchanged.

## 0.9.4

- Auto scales the Elite response to each calibrated motor range. Separate
  PM2.5 and PM10 reports from one source contribute a coarse floor for as
  long as both remain valid. PM1 stays available for inspection.
- [Gas control](docs/apps/purifier/auto-curve.md) distinguishes a local VOC index from
  TVOC in ppb. Elite can probe an optional gas sensor. Smartmi retains
  its original index and history. [Service 91](docs/protocols/service-91/README.md#local-gas-readings)
  distinguishes native ppb from a response-based estimate.

- All five OLED builds use [one control task](mcu/apps/purifier/src/runtime/control.rs).
  Sustained motor supervision qualifies the boot even with a silent radio,
  and the 3H no longer sends a periodic model heartbeat.
- The 3C and 4 Lite simulations expose [read-only service 91 particle data](sim/cortexsim/firmware/segmented/README.md#radio-behaviour).
  A 91:1 probe enables extension reports for the session.

- All OLED models use the [Elite key pitch](docs/drivers/inputs/buzzer.md).
  The four piezo outputs play a short acknowledgement.

- All seven purifiers use [local Auto control](docs/apps/purifier/auto-curve.md). The
  3C and 4 Lite remain simulation targets. A host can tune OLED models.
- The [OLED bar](docs/apps/purifier/oled.md) follows fresh sensor channels and labels
  a dimensionless coarse index separately from PM10 mass.
- The 4 and 4 Pro retain filter diagnostics and accounting at all speeds.
  Missing tag data no longer limits the motor to 600 RPM.

An [earlier build](docs/validation/units.md) ran on two
3H units and one 4 Pro. The five OLED models below share the application.
Elite, 4 and Smartmi have simulator evidence only. The 3C and 4 Lite simulation profiles are outside
this release.

Coming from 0.9.1, with [0.9.3](#093) included:

- The display has a new design, the same on all models.
- Auto, PM2.5, filter life and lights follow the original firmware more closely.
- One application for all five models. The motor has a task of its own on every one of them.
- After a fault the unit starts again by itself, twice. The third time it stays stopped until
  power is cycled.
- A blocked sensor bus no longer costs temperature, humidity and settings.
- The 4 Pro can be updated and taken back to its original firmware.

In detail:

- **All models**: one [application](mcu/apps/purifier/src/main.rs), one board crate and one display crate.
  Each board has its own packed file.
- **All models**: the motor is supervised every 5 ms in an interrupt task. A [timer](docs/apps/purifier/motor-deadlines.md)
  stops the fan's clock 20 ms after the last pass, without the processor.
- **All models**: a [latched motor fault](docs/apps/purifier/fault-stop.md) survives a restart. Only somebody at the unit can clear it.
- **All models**: the display gets its pictures by DMA. A setting whose check fails is written again.
- **3H**: a command that arrives while the settings are read counts more than the stored value.
- **All models**: a fault with a used-up stack stops the fan and restarts the controller, and failed starts
  are counted whatever clock an earlier program has chosen for the backup domain.
- **3H**: stays off when its settings memory is erased or cannot be read, and goes off
  after a factory reset, as the original.
- **3H**: the use of a filter is kept together with the filter it belongs to. An open door discards the tag
  that was read, and a later complete scan replaces an incomplete one.
- **Elite**: the stall timer of the motor begins when its supply is ready.
- **Smartmi**: climate and gas measurements begin again after an interrupted start.
- **All models**: the simulator runs [the file that goes onto a unit](docs/development/build-targets.md#outputs).
  There is one build per board. A release carries only files that
  [ran on a real unit](docs/validation/units.md).
- **All models**: [one table of functions](sim/cortexsim/tests/functions/model_expectations.md), checked by the simulation.
- **Elite, 4, 4 Pro and Smartmi**: PM1.0, PM10, the sensor's fan and serial number,
  the running program and the controller ID on [service 91](docs/protocols/service-91/README.md#3-service-91-properties),
  as on the 3H. `91:3` reports a settings memory fault.
- **All models**: [AutoCurve](docs/apps/purifier/auto-curve.md) starts with local parameters.
  An OLED companion can change Auto and Sleep independently.
- **All models**: `91:14` names the kind of particle sensor and `91:5` the commit.
- All eight profiles [identify H43 sensors](docs/drivers/sensors/particles.md#h43-identity-and-calibration)
  and correct PM2.5 only when the calibration reply is valid.
- **Elite, 4 and 4 Pro**: the [ionizer, the plasma stage and the UV lamp](docs/protocols/miio/properties.md#ionizer-plasma-and-uv)
  run with the fan and go off at once at an open door.
- **Elite and Smartmi**: the particle sensor is switched on, and the filter life comes
  from the filter's tag. An open door switches the unit off for good.
- **Elite, 4, 4 Pro and Smartmi**: after the final motor fault the particle sensor and the
  lights go off.
- **Elite and Smartmi**: the [air-quality light and the light behind the keys](docs/protocols/miio/properties.md#lights).
- **Elite**: the motor has its supply before the clock. The plasma stage stays off
  in Sleep until it is switched on there.
- **3H**: PM2.5 of an H42 sensor is [converted](docs/drivers/sensors/particles.md#h42-calibration) as on the
  original. A raw 300 reads 215 µg/m³.
- All seven purifiers interpolate between [six Auto speeds](docs/apps/purifier/auto-curve.md).
  At 150 µg/m³ the default curve requests its highest speed before ramping.
- **All models**: a [blocked sensor bus](docs/drivers/buses/i2c.md) is freed, also at the start, and
  a read ends safely however late the software is. On one 4 Pro with 0.9.3 temperature and
  humidity stopped reporting during normal operation. A simulated bus blockage
  reproduces those symptoms. The sensor answered again after the update.
  The cause of the original failure remains unknown.
- **Elite, 4 and Smartmi**: [tones](docs/drivers/inputs/buzzer.md#physical-outputs).
- **Elite, 4, 4 Pro and Smartmi**: the host sets the used filter hours. On 4, 4 Pro and
  Smartmi cleaned air and mean PM2.5 are counted.
- **Elite, 4, 4 Pro and Smartmi**: [two keys held](docs/apps/purifier/controls.md#two-keys) ask for
  pairing or reset the unit.
- **All models**: after a fault or a hang the controller [starts again](docs/apps/purifier/fault-stop.md#after-a-stop-on-the-five-oled-profiles)
  in the saved mode. The third time without ten good minutes in between it stays
  stopped until a power cycle. `91:7` tells how the last run ended.
- **4 and Smartmi**: an update offer and three failed starts
  [hand over to the original loader](docs/firmware/update-entry.md#4-4-pro-and-smartmi), as on 4 Pro.
- **Elite**: it [takes a new application itself](docs/firmware/update-entry.md#elite) by XMODEM
  and leaves it for the loader as the original does. A disturbed line cannot hold it there.
- **3H**: the network reset at the keys goes only to a host known to be an original one.
- **3H**: a counter in a memory that was never written counts.
- **3H**: a panic is logged without its text and place. They put source paths of the machine
  that built the file into it, and took 17 KB.

## 0.9.3

- **Display**: one [new design](docs/gallery/walkthrough/README.md) for all five models. PM2.5 is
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
  readable filter tag, the [filter life](docs/apps/purifier/filter-life.md#elite-4-4-pro-and-smartmi) comes from
  the tag, and the air-quality light works. The tag's identity is on service 12,
  the favorite speed on `9:2`, and `2:5` names the band of the requested speed.
  `9:8`, `9:10`, `11:3`, `11:4` and on 4 Pro `9:12` answer as on the original.
  A manual level selects Manual.
- **Elite, 4 and 4 Pro**: with an original Wi-Fi processor the brightness key, held
  for 7 s, [resets the network](docs/apps/purifier/controls.md#elite-4-and-4-pro).
- **4 Pro**: a start of the controller no longer takes the Wi-Fi module down.
- **4 Pro**: after a fault or a hang the application [starts again](docs/apps/purifier/fault-stop.md#after-a-stop-on-the-five-oled-profiles)
  in the saved mode. The third one without ten good minutes in between stays
  stopped until a power cycle.
- **All models**: [`91:7`](docs/protocols/service-91/README.md#last-stop) tells how the previous run
  of the controller ended.
- **Elite, 4, 4 Pro and Smartmi**: the waits for the display and for the host line
  have a limit.
- **4 Pro**: [tones](docs/drivers/inputs/buzzer.md#physical-outputs) and a 3 s watchdog. It
  [hands over to the original loader](docs/firmware/update-entry.md#4-4-pro-and-smartmi) for an update.
  Installed on [one unit](docs/validation/units.md).

## 0.9.1

- **3H**: the [release](https://github.com/IoT-Liberator/Xiaomi-STM32-Embassy/releases/tag/v0.9.1)
  carries the signed controller application and the public key of the signature.
- **Elite, 4, 4 Pro and Smartmi**: for the simulator only.

## 0.9.0

First release, one workspace for five air purifier controllers.

- **3H**: a signed application behind the original bootloader. An earlier build had run
  on a unit.
- **Elite, 4, 4 Pro and Smartmi**: for the simulator only.
- The controller names its version on property `91:5` and in `mcu_version`.
