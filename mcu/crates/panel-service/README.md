# Panel service

[Display wiring and commands](../../../docs/DRIVER_OLED.md) · [UI and fonts](../../../docs/UI_OLED.md) · [Panel actions](../../../docs/PANEL_INPUT.md)

This crate coordinates rendering, input and display transfers. Boards own
the GPIOs, SPI configuration, reset timing and any DMA channel. The
[renderer](../ui/) and [QR encoder](../pairing-qr/) are shared across
all five products.

| Feature | Interfaces | Application |
|---|---|---|
| Base | `Screen`, `KeyInput`, `SerialGestures`, `Mailbox` | Common components |
| `embassy` | `BuzzerRequests`, `IndicatorRequests` | 3H tone and AQI indicator tasks |
| `products` | `Controls`, `ProductPanel`, `status` | Elite, 4, 4 Pro and Smartmi simulations |

## Display contract

Implement [display_core::Interface](../display-core/src/lib.rs) for the board
transport. Keep the byte slice borrowed until the transfer completes.
Supply `delay_ms` for the Elite and 4 family startup sequences. Release
reset before initializing the controller.

[Screen::tick](src/screen.rs) owns one 6144-byte frame and twelve hashes of the
last visible one, one for every eight rows. It processes input before attempting panel I/O when a
status is available. It retries initialization after the caller's delay,
keeps pairing expiry active, sends the full frame on wake or recovery and only
the changed rows otherwise.

## 3H tasks

[app-3h](../../apps/app-3h/src/oled.rs) supplies the [SSD1327](../drivers/ssd1327/)
driver and `Ui::new()`, the 3H profile. Pass normalized samples to
[KeyInput](src/input.rs) and dispatch its timestamped edges to the
[3H gesture engine](../ui-3h/src/input.rs). The separate press result is
for simulator observations. The control task applies each resulting effect.

[Mailbox](src/mailbox.rs) coalesces status, pairing, identify, local input
and notices. `apply` retains the last status and takes pending notifications
once. It runs the pairing callback outside the lock. The [output services](src/outputs.rs)
take board callbacks for tones and indicator brightness.

## Product loop

[app-purifier](../../apps/app-purifier/src/main.rs) uses the same
[product](../profiles/src/wire.rs) for the controller, link, `Controls`
and `ProductPanel`. The UI needs only the availability of Manual mode, the
reading of the bar and the [pictures](../ui/src/art.rs) of the unit, which the
application names so that no others are linked.

1. Supply the actual initial active-high key mask to [Controls::sample](src/controls.rs).
   The service waits until it sees all keys released.
   A held key at startup or an overlapping press is ignored until release.
   For Smartmi, feed validated [serial IDs](../product-inputs/src/lib.rs)
   separately through `gesture`. Disabling gestures clears pending repeats.
2. Forward each returned effect once to [ProductPanel::feedback](src/product.rs).
   `Controls` has already applied the controller request. Elite's
   `take_plasma_toggle` signals a simulated setting change. Pass `Controls::held`
   to `ProductPanel::holding` in every pass for the ring of a held key.
3. Before refresh, call `status_from_link` to consume pairing, identify
   and commissioning state. Host loss cancels both pairing and identify.
   Apply the selected temperature unit.
   `take_chirp` exposes an optional identify tone. These simulator
   applications have no physical buzzer task.
4. Await `panel.tick(now_ms, &status, &mut ports.oled)`. The borrow lasts
   one refresh. Smartmi uses [SSD1320](../drivers/ssd1320/) with DMA.
   Elite and the 4 family use timed SSD1327 variants with blocking SPI.
   A full frame takes about 22–52 ms on the wire depending on the clock.

## Host tests

From the [MCU workspace](../../README.md), the [tests](tests/) use synthetic
state and recording transports for startup ordering, pixel output, controls,
pairing and error recovery. Electrical timing and optical appearance require
hardware measurements.

```sh
cargo test --features panel-service/products -p display-core -p drv-ssd1327 -p drv-ssd1320 -p pairing-qr -p purifier-ui -p panel-service -p ui-3h -p link-service
```
