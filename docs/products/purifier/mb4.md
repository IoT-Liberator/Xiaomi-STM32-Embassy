# Mi Air Purifier 3C · `mb4`

[All purifiers](README.md) · [Product declaration](../../../mcu/products/purifier/mb4/mod.rs) · [Board declaration](../../../mcu/boards/purifier/three_c.rs) · [Pin map](../../boards/purifier/mb4-board.md)

| Identity | Selection |
| --- | --- |
| Model number | unconfirmed |
| Radio | [`zhimi.airpurifier.mb4`](../../../mcu/products/purifier/mb4/protocol.rs) |
| Assembly | provisional mb4 |
| Processor | [STM32F030C8 model, marking unknown](../../../mcu/processors/stm32f030/mod.rs) |
| Execution | Cooperative polling · [Segment panel](../../apps/purifier/controls.md#3c-and-4-lite) |

The reference is MCU version `0006`. The `KeyLayout::COMBINED` key layout and
`zhimi.airpurifier.mb4` radio identity distinguish this profile from
[the other 3C](mb4a.md). Both use the same nominal speed table.
USART1 carries the radio link, USART2 carries particles and I²C2 serves
the settings memory. Particle control on PA8 needs separate evidence
for each version.

[Motor calibration](../../../mcu/products/purifier/three_c.rs) · [Controls](../../apps/purifier/controls.md) · [Particle sensor](../../drivers/sensors/particles.md) · [Radio](../../protocols/miio/README.md) · [Loader and image](../../firmware/image-formats.md)

## Validation

CortexSim starts the observed application at `0x08002000`. Its 56,316 B
executable budget says nothing about a spare partition. This profile rejects
MCU updates. It has no installation or recovery path.

[Segment scenarios](../../../sim/cortexsim/firmware/segmented/README.md) · [Function matrix](../../validation/functions.md) · [Simulation limits](../../simulation/README.md)
