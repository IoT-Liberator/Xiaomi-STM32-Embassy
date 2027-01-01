# Air purifiers

[Product directory](../README.md) · [Purifier behavior](../../apps/purifier/README.md) · [Build targets](../../development/build-targets.md) · [Hardware runs](../../validation/units.md)

Match the full radio identity first. The two 3C profiles have different
namespaces and key layouts. A product selector identifies the build.
Only a verified board marking identifies a particular printed circuit.

| Product | Declaration | Radio profile | Board | Display | Evidence |
| --- | --- | --- | --- | --- | --- |
| [Mi Air Purifier 3H](mb3.md) | [`mb3`](../../../mcu/products/purifier/mb3/mod.rs) | [`zhimi.airpurifier.mb3`](../../../mcu/products/purifier/mb3/protocol.rs) | [AC-M6-B01 · REV 3-XR](../../boards/purifier/ac-m6-b01.md) | SSD1327 | [Unit history](../../validation/units.md) |
| [Xiaomi Smart Air Purifier Elite](meb1.md) | [`meb1`](../../../mcu/products/purifier/meb1/mod.rs) | [`zhimi.airp.meb1`](../../../mcu/products/purifier/meb1/protocol.rs) | [provisional meb1](../../boards/purifier/meb1-board.md) | SSD1327 | OLED simulation |
| [Xiaomi Smart Air Purifier 4](mb5.md) | [`mb5`](../../../mcu/products/purifier/mb5/mod.rs) | [`zhimi.airp.mb5`](../../../mcu/products/purifier/mb5/protocol.rs) | [provisional mb5](../../boards/purifier/mb5-board.md) | SSD1327 | OLED simulation |
| [Xiaomi Smart Air Purifier 4 Pro](vb4.md) | [`vb4`](../../../mcu/products/purifier/vb4/mod.rs) | [`zhimi.airp.vb4`](../../../mcu/products/purifier/vb4/protocol.rs) | [AC-M15-SC_B01 · revision 1.5](../../boards/purifier/ac-m15-sc-b01.md) | SSD1327 | [Unit history](../../validation/units.md) |
| [Smartmi Air Purifier](za1.md) | [`za1`](../../../mcu/products/purifier/za1/mod.rs) | [`zhimi.airpurifier.za1`](../../../mcu/products/purifier/za1/protocol.rs) | [provisional za1](../../boards/purifier/za1-board.md) | SSD1320 | OLED simulation |
| [Mi Air Purifier 3C](mb4.md) | [`mb4`](../../../mcu/products/purifier/mb4/mod.rs) | [`zhimi.airpurifier.mb4`](../../../mcu/products/purifier/mb4/protocol.rs) | [provisional mb4](../../boards/purifier/mb4-board.md) | Segment panel | Segment simulation |
| [Mi Air Purifier 3C](mb4a.md) | [`mb4a`](../../../mcu/products/purifier/mb4a/mod.rs) | [`zhimi.airp.mb4a`](../../../mcu/products/purifier/mb4a/protocol.rs) | [provisional mb4a](../../boards/purifier/mb4a-board.md) | Segment panel | Segment simulation |
| [Xiaomi Smart Air Purifier 4 Lite](rmb1.md) | [`rmb1`](../../../mcu/products/purifier/rmb1/mod.rs) | [`zhimi.airp.rmb1`](../../../mcu/products/purifier/rmb1/protocol.rs) | [provisional rmb1](../../boards/purifier/rmb1-board.md) | Segment panel | Segment simulation |

From `mcu/`, run `cargo xtask inspect --product mb3` with the selector in
the second column. The output includes resolved rates, limiting devices
and memory regions. The [processor profiles](../../processors/README.md)
explain how the silicon marking and peripheral definitions relate.
