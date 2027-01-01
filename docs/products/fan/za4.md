# Smartmi Standing Fan 2S · `za4`

[All products](../README.md) · [Product declaration](../../../mcu/products/fan/za4/mod.rs) · [Board declaration](../../../mcu/boards/fan/za3_za4.rs) · [Pin map](../../boards/fan/README.md)

| Identity | Selection |
| --- | --- |
| Model number | unconfirmed |
| Radio | `zhimi.fan.za4` |
| Reference MCU versions | 0013 and 0014 |
| Assembly | `provisional-za4`, printed marking unknown |
| Execution | Cooperative · [STM32F0-compatible model](../../processors/README.md) |

Both named MiIO references announce BLE product 1058. Version `0013`
announces BLE version 1234, while `0014` announces 0014. The held-stop
action follows the lock setting. The shared pin routes do not establish
PCB interchangeability with Standing Fan 2. Battery behavior is unqualified.

[Application and controls](../../apps/fan/README.md) · [Panel evidence](../../boards/smartmi.md#control-panels) · [Radio sessions](../../../mcu/crates/smartmi-link/src/session.rs)

## Validation

[Host tests](../../validation/README.md#smartmi-fans-and-humidifier) and the
[CortexSim probe](../../../sim/cortexsim/firmware/fan_humidifier/README.md)
exercise a partial application. The loader, physical interlocks and
actuator drive remain unqualified. Keep the original MCU firmware.
There is no installation image or update path.
