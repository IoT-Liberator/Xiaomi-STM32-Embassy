# Smartmi fan boards

The board declarations give the USART1 and I²C2 connections. The [common wiring](lib.rs) supplies the capture timer and the remaining shared observations.
[Standing Fan 2 and 2S](za3_za4.rs) use the same observed connections under
separate provisional board names. [Standing Fan 3](za5.rs) has an additional
display bus and SHT3x probes. The [products](../../products/fan/mod.rs)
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
