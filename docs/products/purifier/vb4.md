# Xiaomi Smart Air Purifier 4 Pro · `vb4`

[All purifiers](README.md) · [Product declaration](../../../mcu/products/purifier/vb4/mod.rs) · [Board declaration](../../../mcu/boards/purifier/ac_m15_sc_b01.rs) · [Pin map](../../boards/purifier/ac-m15-sc-b01.md)

| Identity | Selection |
| --- | --- |
| Model number | AC-M15-SC |
| Radio | [`zhimi.airp.vb4`](../../../mcu/products/purifier/vb4/protocol.rs) |
| Assembly | AC-M15-SC_B01 · revision 1.5 |
| Processor | [GD32F303RCT6](../../../mcu/processors/gd32f30x/mod.rs) |
| Execution | Asynchronous tasks · [SSD1327](../../drivers/displays/oled.md) · [Screens](../../gallery/comparison/4-pro.md) |

UART4 connects to the radio. USART2 carries particle frames. With H44
the OLED bar can follow a unitless coarse index. The radio exposes that
index separately from the numeric PM10 compatibility field. The latter
alone cannot establish a calibrated mass measurement.

TIM4 drives the fan. Both lid and filter contacts can inhibit it. The
padded application starts at `0x08008000` and the loader uses a page mark.

[Motor calibration](../../../mcu/products/purifier/vb4/motor.rs) · [Output settings](../../../mcu/products/purifier/vb4/outputs.rs) · [Controls](../../apps/purifier/controls.md) · [Particle sensor](../../drivers/sensors/particles.md) · [Radio](../../protocols/miio/README.md) · [Loader and image](../../firmware/image-formats.md)

## Validation

[Physical runs](../../validation/units.md) apply to the recorded builds
and units. Check the [installation guide](../../firmware/installation.md) and [recovery procedure](../../firmware/recovery.md)
for this exact product. Use only a matching signed release.

[OLED scenarios](../../../sim/cortexsim/README.md) · [Function matrix](../../validation/functions.md) · [Simulation limits](../../simulation/README.md)
