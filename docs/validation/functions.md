# How model functions are tested

[OLED purifiers](#oled-purifiers) · [3C and 4 Lite](#3c-and-4-lite) · [Smartmi fans and humidifier](#smartmi-fans-and-humidifier)

## OLED purifiers

[Expected functions by model](../../sim/cortexsim/tests/functions/model_expectations.md)
lists the features of each OLED purifier and the reasons for any omissions.
The [test runner](../../sim/cortexsim/tests/functions/main.rs) includes that file at
compile time. Every row has an independent check. A missing feature must also
be tested, for example by requesting the property and checking the refusal.

From `mcu/`, run `cargo xtask sim --board mb3 --suite functions`. Replace
`mb3` with the product selector to test another image. The suite validates
the column labels against the simulator profiles and the row names against
the checks before comparing observations with the selected column.

The update row checks entry into the [update procedure](../firmware/update-entry.md).
The simulated host offers an update without sending a file and observes
a reset. Separate [Elite transfers](../../sim/cortexsim/tests/update/receiver.rs) and
[slot tests](../../sim/stock-bootloader/README.md) exercise reception and
recovery. [Restart tests](../../sim/cortexsim/tests/restart.rs) examine what
runs after a reset.

## 3C and 4 Lite

Run `cargo xtask sim --board mb4` from `mcu/` and repeat for `mb4a` and
`rmb1`. The [segment suite](../../sim/cortexsim/tests/segmented.rs) runs
each packed image against its own wiring and a synthetic UART peer.

| Function | What the scenarios observe |
| --- | --- |
| [Motor](../../sim/cortexsim/tests/segmented/motor.rs) and [fault stop](../../sim/cortexsim/tests/segmented/protection.rs) | Clock, feedback, contact, stall, interrupt masking, watchdog and retained latch |
| [Keys and display](../../sim/cortexsim/tests/segmented/panel.rs) | Key layout, lock, brightness, digit RAM and identify tone |
| [Particles](../../sim/cortexsim/tests/segmented/particles.rs) and [climate](../../sim/cortexsim/tests/segmented/climate.rs) | Frame validation and expiry, H43 dialogue, both H44 layouts and 4 Lite climate recovery |
| [Radio](../../sim/cortexsim/tests/segmented/radio.rs) and [operation](../../sim/cortexsim/tests/segmented/operation.rs) | Identity, replies, report grouping, silent host and refusal of MCU updates |
| [AutoCurve](../../sim/cortexsim/tests/segmented/curve.rs) and [cooperative Auto](../../sim/cortexsim/tests/segmented/air.rs) | Generation checks, motor cap, three external slots, fourth refused, local digits and expiry |
| [Storage](../../sim/cortexsim/tests/segmented/storage.rs) | Preference restore, filter units, rejected reads, interrupted startup and verified writes |

See the [simulation limits](../../sim/cortexsim/firmware/segmented/README.md#limits)
before interpreting a result. The original loader, installation and physical
recovery remain unqualified.

## Smartmi fans and humidifier

The [ARM probe](../../sim/cortexsim/firmware/fan_humidifier/README.md) runs the application libraries with a
synthetic radio. Select a row to inspect the inputs and expected results.
The [scenario source](../../sim/comparison/smartmi/scenarios.rs)
defines the expected UART traffic independently of the applications.

| Check | ZA3 and ZA4 | ZA5 | CA4 |
| --- | --- | --- | --- |
| [Radio identity and settings](../../sim/comparison/smartmi/scenarios.rs) | Named properties, MCU and BLE versions | Numeric properties, both revisions | Numeric properties, revision 0017 |
| [Panel inputs](../../sim/cortexsim/tests/fan_humidifier/panel.rs) | Hold or release stop across unlock | Speed, swing and stop under lock | [Lock setting](../apps/humidifier/README.md#read-and-write-over-the-simulated-radio) only |
| [Control decisions](../../sim/cortexsim/tests/fan_humidifier/decision.rs) | Injected stall, named event | Injected stall, numeric event | Missing observations, tank empty, fault and RH target |
| Climate | No climate properties | [SHT3x over I²C2](../../sim/cortexsim/tests/fan_humidifier/climate.rs) | [SHT3x over GPIO](../../sim/cortexsim/tests/fan_humidifier/ca4_bus.rs) |
| [Restore after interruption](../../sim/cortexsim/tests/fan_humidifier/storage.rs) | Saved speed and indicator preferences | Running lock retained on 0018, cleared on 0024 | Preferences and checkpointed power time |

The [reset tests](../../sim/cortexsim/tests/fan_humidifier/boot.rs) inject faults and exercise
watchdog recovery. The [capacity tests](../../sim/cortexsim/tests/fan_humidifier/capacity.rs)
check the effect of truncated and oversized commands. The [report tests](../../sim/cortexsim/tests/fan_humidifier/reports.rs)
exercise changes and lost acknowledgments. See [local validation](README.md#smartmi-fans-and-humidifier)
to run these without reference firmware. Motor drive, physical panel timing
and EEPROM layout remain [hardware questions](../boards/smartmi.md).
