# Numeric MIoT and named MiIO commands

The radio and MCU exchange text lines over a UART. The protocol profile
selects the announcement order and accepted vocabulary. Numeric MIoT
identifies a property by service and property number. Named MiIO uses
a key. The board declaration selects the UART instance, pins and attached
device. The [UART profiles](../../../mcu/crates/drivers/timing.rs) supply the
required baud rate. The [bus resolver](../../../mcu/crates/bus-config/src/)
derives the divider from the peripheral clock.

| Application | Protocol declarations | Wire behavior |
| --- | --- | --- |
| OLED purifiers | [Product profiles](../../products/purifier/README.md) | [Startup](../miio/README.md#startup) · [Property table](../miio/properties.md) |
| Segment panels | [3C](../../../mcu/products/purifier/mb4/protocol.rs) · [3C variant](../../../mcu/products/purifier/mb4a/protocol.rs) · [4 Lite](../../../mcu/products/purifier/rmb1/protocol.rs) | [Numeric exchange](../miio/README.md#segment-panel-exchange) |
| Standing Fan 2 and 2S | [ZA3](../../../mcu/products/fan/za3/mod.rs) · [ZA4](../../../mcu/products/fan/za4/mod.rs) | [Named commands](../../apps/fan/README.md#radio-property-reference) |
| Standing Fan 3 | [ZA5](../../../mcu/products/fan/za5/mod.rs) | [Numeric commands](../../apps/fan/README.md#radio-property-reference) |
| Evaporative Humidifier 2 | [CA4](../../../mcu/products/humidifier/ca4/mod.rs) | [Numeric commands](../../apps/humidifier/README.md#read-and-write-over-the-simulated-radio) |

Follow the shared [session](../../../mcu/crates/miot-session/src/session.rs)
and [numeric parser](../../../mcu/crates/miot-session/src/numeric.rs) to
the [segment endpoint](../../../mcu/apps/purifier/src/miio/numeric/mod.rs)
or [Smartmi application adapter](../../../mcu/crates/smartmi-link/src/session.rs).
The [OLED line engine](../../../mcu/crates/miio-device/src/device.rs) uses
its own property bindings. [Service 91](../service-91/README.md) belongs
to the purifiers. Fan and humidifier probes retain their reference
dialects and have no update contract.
