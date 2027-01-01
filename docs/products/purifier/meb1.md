# Xiaomi Smart Air Purifier Elite · `meb1`

[All purifiers](README.md) · [Product declaration](../../../mcu/products/purifier/meb1/mod.rs) · [Board declaration](../../../mcu/boards/purifier/meb1_board.rs) · [Pin map](../../boards/purifier/meb1-board.md)

| Identity | Selection |
| --- | --- |
| Model number | Y-600 (inferred) |
| Radio | [`zhimi.airp.meb1`](../../../mcu/products/purifier/meb1/protocol.rs) |
| Assembly | provisional meb1 |
| Processor | [STM32F412 profile, marking unknown](../../../mcu/processors/stm32f412/mod.rs) |
| Execution | Asynchronous tasks · [SSD1327](../../drivers/displays/oled.md) · [Screens](../../gallery/comparison/elite.md) |

The I²C1 memory and tag reader share the faster bus. I²C3 serves the
SHT4x and touch controller. An address probe on that bus cannot establish
whether a gas sensor is fitted. The four-key panel and treatment indicators
use the Elite artwork.

The application handles the length-prefixed transfer. It checks the
staged file before writing the update mark. The subsequent actions of
a physical loader still require confirmation.

[Motor calibration](../../../mcu/products/purifier/meb1/motor.rs) · [Output settings](../../../mcu/products/purifier/meb1/outputs.rs) · [Controls](../../apps/purifier/controls.md) · [Particle sensor](../../drivers/sensors/particles.md) · [Radio](../../protocols/miio/README.md) · [Loader and image](../../firmware/image-formats.md)

## Validation

The update path has simulation coverage only. No installation or release
qualification follows from these runs.

[OLED scenarios](../../../sim/cortexsim/README.md) · [Function matrix](../../validation/functions.md) · [Simulation limits](../../simulation/README.md)
