# Smartmi Evaporative Humidifier 2 · `ca4`

[All products](../README.md) · [Product declaration](../../../mcu/products/humidifier/ca4/mod.rs) · [Board declaration](../../../mcu/boards/humidifier/ca4.rs) · [Pin map](../../boards/humidifier/ca4.md)

| Identity | Selection |
| --- | --- |
| Model number | CJXJSQ04ZM |
| Radio | `zhimi.humidifier.ca4` |
| Reference MCU versions | 0017 |
| Assembly | `provisional-ca4`, printed marking unknown |
| Execution | Cooperative · [STM32F0-compatible model](../../processors/README.md) |

The numeric MIoT profile announces the MCU version first and uses BLE
product 1366. A target humidity of 30–80% is accepted. Water reports
are raw values from 0 to 128. Their conversion to the percentage on the
physical panel remains unknown. The climate bus and the auxiliary USART
are separate interfaces.

[Application and controls](../../apps/humidifier/README.md) · [Panel evidence](../../boards/smartmi.md#control-panels) · [Radio sessions](../../../mcu/crates/smartmi-link/src/session.rs)

## Validation

[Host tests](../../validation/README.md#smartmi-fans-and-humidifier) and the
[CortexSim probe](../../../sim/cortexsim/firmware/fan_humidifier/README.md)
exercise a partial application. The loader, physical interlocks and
actuator drive remain unqualified. Keep the original MCU firmware.
There is no installation image or update path.
