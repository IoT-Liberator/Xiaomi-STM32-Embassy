# Panel service

[Display wiring and commands](../../../docs/DRIVER_OLED.md) · [UI and fonts](../../../docs/UI_OLED.md) · [Panel actions](../../../docs/PANEL_INPUT.md)

This crate coordinates rendering, input and display transfers. Boards own
the GPIOs, SPI configuration, reset timing and any DMA channel. The
[renderer](src/ui.rs) and [QR encoder](../pairing-qr/) are shared across
all five OLED products. The [common control task](../../apps/purifier/src/runtime/control.rs)
uses the appropriate panel and input adapters.

| Feature | Interfaces | Application |
|---|---|---|
| Always | `Screen`, `KeyInput`, `SerialGestures`, `Mailbox` | All five models |
| Always | `Controls`, `ProductPanel`, `status` | Elite, 4, 4 Pro and Smartmi |
| `embassy` | `BuzzerRequests`, `IndicatorRequests` | 3H tone and AQI indicator tasks |

## Display contract

Implement [display_core::Interface](../display-core/src/lib.rs) for the board
transport. Keep the byte slice borrowed until the transfer completes.
Supply `delay_ms` for the Elite and 4 family startup sequences. Release
reset before initializing the controller.

[Screen::tick](src/panel/screen.rs) owns one 6144-byte frame and twelve hashes of the
last visible one, one for every eight rows. It processes input before attempting panel I/O when a
status is available. It retries initialization after the caller's delay,
keeps pairing expiry active and sends a full frame on wake or recovery.
Otherwise it sends one window from the first changed band to the last.

## 3H tasks

[3H panel task](../../apps/purifier/src/ui/panel.rs) supplies the [SSD1327](../drivers/ssd1327/)
driver and `Ui::with_profile(Profile::THREE_H)`. Pass normalized samples to
[KeyInput](src/panel/input.rs) and dispatch its timestamped edges to the
[3H gesture engine](src/keys/mod.rs). The control task consumes the
[queued effects](../../apps/purifier/src/ui/effects.rs).

[Mailbox](src/panel/mailbox.rs) coalesces status, pairing, identify, local input
and notices. `apply` retains the last status and takes pending notifications
once. It runs the pairing callback outside the lock. The [output services](src/panel/outputs.rs)
take board callbacks for tones and indicator brightness.

## Elite, 4, 4 Pro and Smartmi

The [control task](../../apps/purifier/src/runtime/control.rs) uses the same
[product](../profiles/src/wire.rs) for the controller, link, `Controls`
and `ProductPanel`. The panel profile supplies the availability of Manual
mode and the [pictures](src/art.rs) of the unit. The live status selects
the right-hand bar for every OLED panel. The [local selection](src/panel/product.rs)
uses a fresh H44 index first, then the gas index, H42 PM10 or PM2.5.
The [Auto view](src/panel/sources.rs) follows the winning external demand
or shows a gas demand bar when gas wins. The numeric PM10 compatibility
field remains separate. Without any reading the bar disappears.

1. Supply the actual initial active-high key mask to [Controls::sample](src/panel/controls.rs).
   The service waits until it sees all keys released.
   A held key at startup or an overlapping press is ignored until release.
   For Smartmi, feed validated [serial IDs](../product-inputs/src/lib.rs)
   separately through `gesture`. Disabling gestures clears pending repeats.
2. Forward each returned effect once to [ProductPanel::feedback](src/panel/product.rs).
   `Controls` has already applied the controller request. Elite's
   `take_plasma_toggle` tells the application to switch the plasma stage. Pass `Controls::held`
   to `ProductPanel::holding` in every pass for the ring of a held key.
3. Before refresh, call `status_from_link` to consume pairing, identify
   and commissioning state. Host loss cancels both pairing and identify.
   Apply the selected temperature unit.
   `take_chirp` tells when to play the identify tone, which the application
   sends to the buzzer.
4. Send `panel.snapshot(status)` to the display task. Its `PanelOutput`
   keeps the framebuffer and transfer history. Call `output.tick(now_ms,
   update, &mut oled)` there. Smartmi uses [SSD1320](../drivers/ssd1320/) with DMA.
   Elite and the 4 family use timed SSD1327 variants with DMA.
   At the [configured SPI clocks](../../boards/purifier-boards/src/clocks/timing.rs)
   a full frame takes about 22–52 ms on these four boards and 7 ms on 3H.

## Host tests

From the [MCU workspace](../../README.md), the [tests](tests/) use synthetic
state and recording transports for startup ordering, pixel output, controls,
pairing and error recovery. Electrical timing and optical appearance require
hardware measurements.

```sh
cargo test -p display-core -p drv-ssd1327 -p drv-ssd1320 -p pairing-qr -p purifier-ui -p link-service
```
