# Panel service

[Display wiring and commands](../../../docs/drivers/displays/oled.md) · [UI and fonts](../../../docs/apps/purifier/oled.md) · [Panel actions](../../../docs/apps/purifier/controls.md)

The control task owns [Panel](../../apps/purifier/src/ui/panel.rs).
The input tasks supply timestamped samples and the display task receives
replaceable pictures. The same [product declaration](../../../docs/products/purifier/README.md)
selects the controller's speeds, key roles, pictures and link protocol for all
five OLED boards.

## From key to picture

1. [Input tasks](../../apps/purifier/src/ui/keys.rs) obtain debounced edges,
   masks or serial bytes. Each sample has an acquisition time. The FIFO
   preserves order. [KeyInput](src/panel/input.rs) qualifies independent
   lines. The [serial decoder](../product-inputs/src/lib.rs) supplies
   validated IDs. Disabling gestures clears the gesture state.
2. The [control task](../../apps/purifier/src/runtime/control.rs) calls
   [ProductPanel::input](src/panel/product.rs) for each queued input.
   [Controls::sample_with_display](src/keys/panel.rs) uses the [key map](src/keys/layout.rs)
   for the allowed pair and the action of each key. The
   [press clock](../purifier-core/src/panel/tracker.rs) measures holds
   from sample times. The [segment key adapter](../../apps/purifier/src/segment_keys.rs)
   uses the same press clock once per independent key.
3. [Effect::apply](../purifier-core/src/panel/effect.rs) updates local
   settings. [ProductPanel::feedback](src/panel/product.rs) handles host
   requests and notices. The application handles
   [device effects](../../apps/purifier/src/ui/effects.rs) such as fan
   restart, filter reset and plasma. These steps run before the next
   input, even during display recovery.
4. `status_from_link` consumes pairing, Identify and commissioning requests,
   applies the temperature unit and projects the sensor values. Host loss
   cancels pairing and Identify. The [local bar](src/panel/product.rs)
   uses a fresh H44 index first, then the gas index, H42 PM10 or PM2.5.
   The [Auto view](src/panel/sources.rs) follows the winning external demand
   or shows a gas demand bar when gas wins. Numeric PM10 remains separate.
   Without a reading the bar disappears. `take_chirp` delivers each Identify
   tone once to the [control pass](../../apps/purifier/src/runtime/control.rs).
   It starts the [speaker timer](../../boards/purifier-boards/src/resources/control.rs)
   directly. During an MCU update handoff the control task silences the
   speaker before sending the stop request to the motor interrupt.
5. `snapshot` copies the complete logical display to a signal. Only the
   latest pending picture matters. The [display task](../../apps/purifier/src/ui/display.rs)
   owns the framebuffer and transfer history. Key input and sound requests
   use their own paths.

## Display contract

The [board binding](../../boards/purifier-boards/src/drivers/display.rs)
selects a concrete `DisplayWiring` implementation from the hardware of the
pin map. It owns reset timing and the startup sequence. The 3H uses
[SSD1327](../drivers/ssd1327/), Elite and the 4 family use timed SSD1327
variants, and Smartmi uses [SSD1320](../drivers/ssd1320/). The
[transport](../../boards/purifier-boards/src/drivers/oled.rs) implements
[display_core::Interface](../display-core/src/lib.rs), keeps the byte slice
borrowed until DMA completes and supplies the controller delays.

[Screen::tick](src/panel/screen.rs) holds one 6144-byte frame and twelve
hashes, one for each band of eight rows. It sends a full frame on wake or
recovery. Otherwise it sends one window from the first changed band to the
last. The one-second retry delay runs from the start of a failed
initialization or from the end of a failed transfer. The control task
continues to time holds and expire pairing during the pause.
At the [configured SPI clocks](../../../docs/architecture/clock-tree.md#worked-example)
the full-frame pixel payload alone takes about 6.55–14.04 ms. The 50 ms
publication interval permits a later snapshot to replace a pending one.

## Adding an OLED board

Use the [board guide](../../../docs/development/source-map.md) to register the
hardware. Bind the physical keys and controller in the board adapter.
Select key roles and enclosure artwork in the
[product declaration](../../products/purifier/mb3/mod.rs).
Reuse the control task, `ProductPanel` and `Screen`. A revision that
shares the same hardware reuses its controller and keys.

## Host tests

From the [MCU workspace](../../README.md), the [tests](tests/) use synthetic
state and recording transports for startup ordering, pixel output, controls,
pairing and error recovery. Electrical timing and optical appearance require
hardware measurements.

```sh
cargo test -p display-core -p drv-ssd1327 -p drv-ssd1320 -p pairing-qr -p purifier-ui -p link-service
```
