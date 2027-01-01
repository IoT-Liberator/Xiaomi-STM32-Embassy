# Smartmi Standing Fan 3 · `za5`

[All products](../README.md) · [Product declaration](../../../mcu/products/fan/za5/mod.rs) · [Board declaration](../../../mcu/boards/fan/za5.rs) · [Pin map](../../boards/fan/README.md)

| Identity | Selection |
| --- | --- |
| Model number | ZLBPLDS05ZM (inferred) |
| Radio | `zhimi.fan.za5` |
| Reference MCU versions | 0018 and 0024 |
| Assembly | `provisional-za5`, printed marking unknown |
| Execution | Cooperative · [STM32F0-compatible model](../../processors/README.md) |

Both numeric MIoT revisions use BLE product 2334. The `0018` reference
can restore the child lock after an interruption while running. Restarts
remain off. The indicator bus at `0x23` and the SHT3x-compatible
transactions are distinct. Individual display channels still need mapping.

[Application and controls](../../apps/fan/README.md) · [Panel evidence](../../boards/smartmi.md#control-panels) · [Radio sessions](../../../mcu/crates/smartmi-link/src/session.rs)

## Validation

[Host tests](../../validation/README.md#smartmi-fans-and-humidifier) and the
[CortexSim probe](../../../sim/cortexsim/firmware/fan_humidifier/README.md)
exercise a partial application. The loader, physical interlocks and
actuator drive remain unqualified. Keep the original MCU firmware.
There is no installation image or update path.
