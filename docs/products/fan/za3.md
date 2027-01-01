# Smartmi Standing Fan 2 · `za3`

[All products](../README.md) · [Product declaration](../../../mcu/products/fan/za3/mod.rs) · [Board declaration](../../../mcu/boards/fan/za3_za4.rs) · [Pin map](../../boards/fan/README.md)

| Identity | Selection |
| --- | --- |
| Model number | unconfirmed |
| Radio | `zhimi.fan.za3` |
| Reference MCU versions | 0013 |
| Assembly | `provisional-za3`, printed marking unknown |
| Execution | Cooperative · [STM32F0-compatible model](../../processors/README.md) |

The named MiIO profile announces BLE product 1059 and version 1234.
It hides the gear until selection. The decoded held-stop action follows
the lock setting. The observed EEPROM bus and indicator evidence leave
the sensor population and display wiring unresolved.

[Application and controls](../../apps/fan/README.md) · [Panel evidence](../../boards/smartmi.md#control-panels) · [Radio sessions](../../../mcu/crates/smartmi-link/src/session.rs)

## Validation

[Host tests](../../validation/README.md#smartmi-fans-and-humidifier) and the
[CortexSim probe](../../../sim/cortexsim/firmware/fan_humidifier/README.md)
exercise a partial application. The loader, physical interlocks and
actuator drive remain unqualified. Keep the original MCU firmware.
There is no installation image or update path.
