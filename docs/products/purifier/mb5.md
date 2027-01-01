# Xiaomi Smart Air Purifier 4 · `mb5`

[All purifiers](README.md) · [Product declaration](../../../mcu/products/purifier/mb5/mod.rs) · [Board declaration](../../../mcu/boards/purifier/mb5_board.rs) · [Pin map](../../boards/purifier/mb5-board.md)

| Identity | Selection |
| --- | --- |
| Model number | unconfirmed |
| Radio | [`zhimi.airp.mb5`](../../../mcu/products/purifier/mb5/protocol.rs) |
| Assembly | provisional mb5 |
| Processor | [GD32F30x RC profile, marking unknown](../../../mcu/processors/gd32f30x/mod.rs) |
| Execution | Asynchronous tasks · [SSD1327](../../drivers/displays/oled.md) · [Screens](../../gallery/comparison/4.md) |

The three keys, two contacts and active fan timer belong to this board.
TIM2 drives PA1. UART4 carries particle traffic while USART1 connects to
the radio. EEPROM, tag reader and SHT4x share I²C1.

The application starts at `0x08008000`. The update entry uses a page mark.
Sharing that mechanism with 4 Pro does not establish hardware interchangeability.

[Motor calibration](../../../mcu/products/purifier/mb5/motor.rs) · [Output settings](../../../mcu/products/purifier/mb5/outputs.rs) · [Controls](../../apps/purifier/controls.md) · [Particle sensor](../../drivers/sensors/particles.md) · [Radio](../../protocols/miio/README.md) · [Loader and image](../../firmware/image-formats.md)

## Validation

The update path has simulation coverage only. No installation or release
qualification follows from these runs.

[OLED scenarios](../../../sim/cortexsim/README.md) · [Function matrix](../../validation/functions.md) · [Simulation limits](../../simulation/README.md)
