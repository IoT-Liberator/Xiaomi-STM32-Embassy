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
