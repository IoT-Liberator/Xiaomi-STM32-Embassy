# Xiaomi Smart Air Purifier 4 Lite · `rmb1`

[All purifiers](README.md) · [Product declaration](../../../mcu/products/purifier/rmb1/mod.rs) · [Board declaration](../../../mcu/boards/purifier/rmb1_board.rs) · [Pin map](../../boards/purifier/rmb1-board.md)

| Identity | Selection |
| --- | --- |
| Model number | AC-M17-SC (inferred) |
| Radio | [`zhimi.airp.rmb1`](../../../mcu/products/purifier/rmb1/protocol.rs) |
| Assembly | provisional rmb1 |
| Processor | [STM32F030C8 model, marking unknown](../../../mcu/processors/stm32f030/mod.rs) |
| Execution | Cooperative polling · [Segment panel](../../apps/purifier/controls.md#3c-and-4-lite) |

`KeyLayout::MODE_WITH_WAKE` maps the two keys. The `PARTICLES_AND_CLIMATE`
map places the readings on the segment panel. USART2 is the radio interface
and USART1 carries particle frames. The SHT4x uses I²C2 separately from
the EEPROM on I²C1. TIM14 drives the fan.

There is no qualified particle recovery pin. A line with unconfirmed
electrical function must stay untouched.

[Motor calibration](../../../mcu/products/purifier/rmb1/motor.rs) · [Controls](../../apps/purifier/controls.md) · [Particle sensor](../../drivers/sensors/particles.md) · [Radio](../../protocols/miio/README.md) · [Loader and image](../../firmware/image-formats.md)

## Validation

CortexSim starts the observed application at `0x08002000`. Its 56,316 B
executable budget says nothing about a spare partition. This profile rejects
MCU updates. It has no installation or recovery path.

[Segment scenarios](../../../sim/cortexsim/firmware/segmented/README.md) · [Function matrix](../../validation/functions.md) · [Simulation limits](../../simulation/README.md)
