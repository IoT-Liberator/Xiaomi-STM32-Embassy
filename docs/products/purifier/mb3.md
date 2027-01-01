# Mi Air Purifier 3H · `mb3`

[All purifiers](README.md) · [Product declaration](../../../mcu/products/purifier/mb3/mod.rs) · [Board declaration](../../../mcu/boards/purifier/ac_m6_b01.rs) · [Pin map](../../boards/purifier/ac-m6-b01.md)

| Identity | Selection |
| --- | --- |
| Model number | AC-M6-SC |
| Radio | [`zhimi.airpurifier.mb3`](../../../mcu/products/purifier/mb3/protocol.rs) |
| Assembly | AC-M6-B01 · REV 3-XR |
| Processor | [STM32F412RET6](../../../mcu/processors/stm32f412/mod.rs) |
| Execution | Asynchronous tasks · [SSD1327](../../drivers/displays/oled.md) · [Screens](../../gallery/comparison/3h.md) |

The touch controller has its own I²C3 bus. The FT24C64A EEPROM at `0x50`,
an SHT3x-compatible sensor at `0x44` and an RFID reader at `0x28` share
I²C1. The MCU reads particles on USART6 and controls the fan on TIM5.
The 16 MHz crystal frequency is inferred from the original clock setup.

The OEM loader calls the entry table at `0x0800C200` after the 512-byte
native header. The [runtime vectors](../../firmware/handoff.md) start at
`0x0800C400` in the same 208 KiB slot.

[Motor calibration and airflow](../../../mcu/products/purifier/mb3/motor.rs) · [Output settings](../../../mcu/products/purifier/mb3/outputs.rs) · [Controls](../../apps/purifier/controls.md) · [Particle sensor](../../drivers/sensors/particles.md) · [Radio](../../protocols/miio/README.md) · [Loader and image](../../firmware/image-formats.md)

## Validation

[Physical runs](../../validation/units.md) apply to the recorded builds
and units. Check the [installation guide](../../firmware/installation.md) and [recovery procedure](../../firmware/recovery.md)
for this exact product. Use only a matching signed release.

[OLED scenarios](../../../sim/cortexsim/README.md) · [Function matrix](../../validation/functions.md) · [Simulation limits](../../simulation/README.md)
