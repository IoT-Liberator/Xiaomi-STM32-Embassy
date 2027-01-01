# Mi Air Purifier 3C · `mb4a`

[All purifiers](README.md) · [Product declaration](../../../mcu/products/purifier/mb4a/mod.rs) · [Board declaration](../../../mcu/boards/purifier/three_c.rs) · [Pin map](../../boards/purifier/mb4a-board.md)

| Identity | Selection |
| --- | --- |
| Model number | unconfirmed |
| Radio | [`zhimi.airp.mb4a`](../../../mcu/products/purifier/mb4a/protocol.rs) |
| Assembly | provisional mb4a |
| Processor | [STM32F030C8 model, marking unknown](../../../mcu/processors/stm32f030/mod.rs) |
| Execution | Cooperative polling · [Segment panel](../../apps/purifier/controls.md#3c-and-4-lite) |

The reference is MCU version `0012`. This profile uses the
`KeyLayout::MODE_WITH_LOCK` key layout and reports `zhimi.airp.mb4a`. The
[other 3C](mb4.md) shares its speed table, USART1 radio route and USART2
particle route. The PA8 observations and key semantics are specific to
each profile. The firmware version does not identify a printed PCB revision.

[Motor calibration](../../../mcu/products/purifier/three_c.rs) · [Controls](../../apps/purifier/controls.md) · [Particle sensor](../../drivers/sensors/particles.md) · [Radio](../../protocols/miio/README.md) · [Loader and image](../../firmware/image-formats.md)

## Validation

CortexSim starts the observed application at `0x08002000`. Its 56,316 B
executable budget says nothing about a spare partition. This profile rejects
MCU updates. It has no installation or recovery path.

[Segment scenarios](../../../sim/cortexsim/firmware/segmented/README.md) · [Function matrix](../../validation/functions.md) · [Simulation limits](../../simulation/README.md)
