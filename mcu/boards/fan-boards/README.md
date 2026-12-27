# Smartmi fan boards

The [board profiles](src/lib.rs) hold the static pin and peripheral
observations for ZA3, ZA4 and ZA5. They build as a library and supply no
device image or HAL initialization.

See the [Smartmi board comparison](../../../docs/SMARTMI_BOARDS.md#fan-pin-map)
for the pin map, revision differences and scenario evidence. The
[fan application](../../apps/fan/README.md) documents simulated control
and device limits.
