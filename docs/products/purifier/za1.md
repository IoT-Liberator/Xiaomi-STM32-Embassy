# Smartmi Air Purifier · `za1`

[All purifiers](README.md) · [Product declaration](../../../mcu/products/purifier/za1/mod.rs) · [Board declaration](../../../mcu/boards/purifier/za1_board.rs) · [Pin map](../../boards/purifier/za1-board.md)

| Identity | Selection |
| --- | --- |
| Model number | unconfirmed |
| Radio | [`zhimi.airpurifier.za1`](../../../mcu/products/purifier/za1/protocol.rs) |
| Assembly | provisional za1 |
| Processor | [GD32F30x RE profile, marking unknown](../../../mcu/processors/gd32f30x/mod.rs) |
| Execution | Asynchronous tasks · [SSD1320](../../drivers/displays/oled.md) · [Screens](../../gallery/comparison/smartmi.md) |

USART1 receives gestures, USART2 exchanges radio messages and UART4
carries particle frames. The SHT3x and the gas sensor share I²C2.
The display uses SPI mode 3 with a sixteen-byte column offset.

The padded application starts at `0x08002000`. Its update mark sits on
a different page from the 4 and 4 Pro marks.

[Motor calibration](../../../mcu/products/purifier/za1/motor.rs) · [Output settings](../../../mcu/products/purifier/za1/outputs.rs) · [Controls](../../apps/purifier/controls.md) · [Particle sensor](../../drivers/sensors/particles.md) · [Radio](../../protocols/miio/README.md) · [Loader and image](../../firmware/image-formats.md)

## Validation

The update path has simulation coverage only. No installation or release
qualification follows from these runs.

[OLED scenarios](../../../sim/cortexsim/README.md) · [Function matrix](../../validation/functions.md) · [Simulation limits](../../simulation/README.md)
