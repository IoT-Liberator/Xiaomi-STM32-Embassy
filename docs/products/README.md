# Product directory

A product selects its application, board and radio profile. A provisional
board name keeps an observed route separate from an unknown PCB marking.
Use the full model string to distinguish variants sold under similar names.

| Family | Product and selector | Application | Board evidence |
| --- | --- | --- | --- |
| Air purifiers | [Seven models, eight profiles](purifier/README.md) | [Air control and motor safety](../apps/purifier/README.md) | [Pin maps](../README.md#air-purifiers) |
| Smartmi fans | [Standing Fan 2 · za3](fan/za3.md) · [2S · za4](fan/za4.md) · [3 · za5](fan/za5.md) | [Wind and swing](../apps/fan/README.md) | [Fan routes](../boards/fan/README.md) |
| Smartmi humidifiers | [Evaporative Humidifier 2 · ca4](humidifier/ca4.md) | [Water and humidity](../apps/humidifier/README.md) | [CA4 routes](../boards/humidifier/ca4.md) |

The [purifier catalogue](../../mcu/products/purifier/catalogue.rs) selects
a loader contract. The [fan](../../mcu/products/fan/mod.rs) and
[humidifier](../../mcu/products/humidifier/mod.rs) catalogues contain
partial specifications. Their simulated applications cannot produce
installable firmware.

[Processor definitions](../processors/README.md) · [Inspect a product](../development/build-targets.md) · [Hardware evidence](../validation/units.md) · [Documentation](../README.md)
