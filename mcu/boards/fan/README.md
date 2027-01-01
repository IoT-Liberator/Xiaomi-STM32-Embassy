# Smartmi fan boards

Each `board!` declaration shows the observed UART, I²C, ADC, oscillation,
timer outputs and capture input. [Standing Fan 2 and 2S](za3_za4.rs)
share the observed wiring under separate provisional board names.
[Standing Fan 3](za5.rs) has an additional display bus and SHT3x probes.
The [shared probe adapter](../stm32f0-wiring/probe.rs) derives UART and I²C
muxes from the selected pins. The [fan adapter](lib.rs) preserves the
observed timer muxes for independent checks. The [products](../../products/fan/mod.rs)
select these maps independently of the radio version. The board library
supplies no device image or HAL initialization.

See the [Smartmi board comparison](../../../docs/boards/fan/README.md)
for the pin map, revision differences and scenario evidence. The
[fan application](../../apps/fan/README.md) documents simulated control
and device limits.

Use `cargo xtask inspect --product za3 --explain` (or `za4` or `za5`)
from `mcu/` to see the checked probe resources. The product resolver uses
the STM32F030C8 register-map model to check GPIO, USART, I²C and timer
ownership and derive the nominal radio divider. The exact fitted silicon
and pin electrical limits remain unconfirmed. The observed radio DMA
setup has no qualified lane or interrupt assignment in the profile.
Observed timer muxing and capture do not identify drive loads, electrical
levels, safe-off behavior, or physical timing. Display wiring on ZA3
and ZA4 and the loader on all three remain unverified.
