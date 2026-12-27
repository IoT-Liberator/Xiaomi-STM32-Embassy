# How model functions are tested

[OLED purifiers](#oled-purifiers) · [3C and 4 Lite](../sim/segmented/README.md) · [Smartmi fans and humidifier](#smartmi-fans-and-humidifier)

## OLED purifiers

[Expected functions by model](../sim/cortexsim/tests/functions/model_expectations.md)
lists the features of each OLED purifier and the reasons for any omissions.
The [test runner](../sim/cortexsim/tests/functions/main.rs) includes that file at
compile time. Every row has an independent check. A missing feature must also
be tested, for example by requesting the property and checking the refusal.

From `mcu/`, run `cargo xtask sim --board mb3 --suite functions`. Replace
`mb3` with the product selector to test another image. The suite validates
the column labels against the simulator profiles and the row names against
the checks before comparing observations with the selected column.

The update row checks entry into the [update procedure](UPDATE_ENTRY.md).
The simulated host offers an update without sending a file and observes
a reset. Separate [Elite transfers](../sim/cortexsim/tests/update/receiver.rs) and
[slot tests](../sim/stock-bootloader/README.md) exercise reception and
recovery. [Restart tests](../sim/cortexsim/tests/restart.rs) examine what
runs after a reset.

## Smartmi fans and humidifier

The [ARM probe](../sim/f0/README.md) runs the application libraries with a
synthetic radio. Select a row to inspect the inputs and expected results.
The [gallery](SMARTMI_GALLERY.md) illustrates the same control decisions on
the host. The table below is a reading guide. The independent UART
expectations live in the [scenario source](../sim/f0/comparison/scenarios.rs).

| Check | ZA3 and ZA4 | ZA5 | CA4 |
| --- | --- | --- | --- |
| [Radio identity and settings](../sim/f0/comparison/scenarios.rs) | Named properties, MCU and BLE versions | Numeric properties, both revisions | Numeric properties, revision 0017 |
| [Panel inputs](../sim/f0/scenarios/panel.rs) | Hold or release stop across unlock | Speed, swing and stop under lock | [Lock setting](HUMIDIFIER.md#read-and-write-over-the-simulated-radio) only |
| [Control decisions](../sim/f0/scenarios/decision.rs) | Injected stall, named event | Injected stall, numeric event | Missing observations, tank empty, fault and RH target |
| Climate | No climate properties | [SHT3x over I²C2](../sim/f0/scenarios/climate.rs) | [SHT3x over GPIO](../sim/f0/scenarios/ca4_bus.rs) |
| [Restore after interruption](../sim/f0/scenarios/storage.rs) | Saved speed and indicator preferences | Running lock retained on 0018, cleared on 0024 | Preferences and checkpointed power time |

The [reset tests](../sim/f0/scenarios/boot.rs) inject faults and exercise
watchdog recovery. The [capacity tests](../sim/f0/scenarios/capacity.rs)
check the effect of truncated and oversized commands. The [report tests](../sim/f0/scenarios/reports.rs)
exercise changes and lost acknowledgments. See [local validation](LOCAL_VALIDATION.md#smartmi-fans-and-humidifier)
to run these without reference firmware. Motor drive, physical panel timing
and EEPROM layout remain [hardware questions](SMARTMI_BOARDS.md).
