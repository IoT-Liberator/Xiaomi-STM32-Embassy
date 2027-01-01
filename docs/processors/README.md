# Processor profiles

The [processor declaration](../../mcu/processors/lib.rs) describes the core,
internal memory banks, clock constraints, peripheral definitions and
vector relocation mechanism. A [board](../../mcu/boards/) supplies
the observed chip marking, oscillator, selected system clock and wiring.
Choose the processor definition by its peripheral contract. A compatible
register description alone cannot identify the fitted component.

| Profile | Core | Flash / SRAM in the model | Vectors | Products |
| --- | --- | --- | --- | --- |
| [STM32F412RE](../../mcu/processors/stm32f412/mod.rs) | Cortex-M4F | 512 / 256 KiB | VTOR | [3H](../products/purifier/mb3.md), [Elite](../products/purifier/meb1.md) |
| [GD32F30x RC](../../mcu/processors/gd32f30x/mod.rs) | Cortex-M4F | 256 / 48 KiB | VTOR | [4](../products/purifier/mb5.md), [4 Pro](../products/purifier/vb4.md) |
| [GD32F30x RE](../../mcu/processors/gd32f30x/mod.rs) | Cortex-M4F | 512 / 64 KiB | VTOR | [Smartmi purifier](../products/purifier/za1.md) |
| [STM32F030C8](../../mcu/processors/stm32f030/mod.rs) | Cortex-M0 | 64 / 8 KiB | SRAM remap | [3C](../products/purifier/mb4.md), [3C variant](../products/purifier/mb4a.md), [4 Lite](../products/purifier/rmb1.md), [Smartmi probes](../boards/smartmi.md) |

The 3H has a confirmed STM32F412RET6 marking. The 4 Pro has a
GD32F303RCT6. The GD32 profiles use STM32F103RC or RE peripheral
definitions with a [clock adapter](../../mcu/boards/purifier-boards/src/clocks/mod.rs).
The [clock plans and pad limits](../architecture/clock-tree.md) apply to
the selected processor profile at the documented electrical conditions.
The 3C and 4 Lite applications reserve 192 B of SRAM for vectors,
32 B for radio reception and 4 B for the retained motor latch.
The [fan and humidifier probe](../../sim/cortexsim/firmware/fan_humidifier/BOOT.md)
has a separate synthetic handoff.

The [memory resolver](../../mcu/products/purifier/memory.rs) combines the
selected [loader](../../mcu/loaders/purifier.rs) with
processor memory and reservations. Inspect the result with
`cargo xtask inspect --product mb3` from `mcu/`. Modelled flash capacity
does not qualify an erase address or an installation procedure.

[Clock derivation](../../mcu/crates/bus-config/src/clock.rs) · [Bus constraints](../drivers/README.md) · [Image formats](../firmware/image-formats.md) · [Build profiles](../development/build-targets.md)
