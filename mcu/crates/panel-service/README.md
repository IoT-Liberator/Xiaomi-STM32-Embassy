# Connecting a panel

The board configures reset, SPI clock and mode, chip select, command/data
selection and DMA. Its `display_core::Interface` must keep the slice
borrowed until the transfer has completed. Pass the resulting controller to
`Screen::tick`. That service owns the only 6144-byte frame. It redraws the
full screen on wake and after a transport failure. A driver can also flush
a `Window` using the same frame. Narrow windows transfer each selected row
segment separately, including the other half of an odd pixel pair.

The 3H application uses `drv-ssd1327` with its existing reset and SPI timing.
`drv-ssd1320` supports a 128 by 96 viewport starting at byte column 16.
It requires board-specific timing and hardware verification before deployment.
Its startup clears the caller's frame and turns on the display. Pixel and
command tests use synthetic images and recording transports.

The application builds `purifier_ui::Profile` from the presence of the manual
speed table and the number of usable favorite levels. The renderer never needs
RPM values. The default `Ui::new()` retains 3H gesture hints. Other profiles
start with empty hints and may supply their own. The original 3H public paths,
gesture engine, golden comparisons and font generator remain under
[`ui-3h`](../ui-3h). The renderer and generated assets live under
[`ui`](../ui). QR validation and rendering share [`pairing-qr`](../pairing-qr).

Feed active-high logical samples to `KeyInput`. Send its timestamped edges to
the gesture engine. The separate press result is for observations only. The
3H engine emits one action stream, including a power change on release after
at least 3000 ms. Input runs even if panel initialization fails. A serial
sensor supplies validated IDs to `SerialGestures` and maps accepted IDs to
effects using the product's policy. UART framing, policy and the choice of
physical keys remain product responsibilities.

Use `Mailbox` to coalesce display updates. The application maps link-specific
pairing requests to show, window and hide actions. The callback runs outside
the lock. Keep payloads out of diagnostics. The `embassy` feature adds the
buzzer scheduler and indicator task, which take board-provided output functions.

## Product panels

The `products` feature adds `ProductPanel` and `Controls`. Supply the same
product selected for the controller and link. Call `status_from_link` before
each refresh. It consumes the pending QR and identify requests in that order.
Host loss dismisses both. An identify request supplies one chirp through
`take_chirp`. The caller maps any non-default temperature unit.

| Panel | Addressing and startup | Active-high input bits, lowest first |
|---|---|---|
| Elite | SSD1327, offset before remap, 18 commands | I2C status bits for power, mode, simulated plasma, rear key |
| 4 and 4 Pro | SSD1327, remap before offset, 18 commands | Power, mode, rear key |
| Smartmi | SSD1320, 25 transfers including the 6144-byte black frame | Front and rear keys |

For the newer SSD1327 variants the board supplies `Interface::delay_ms` for
the pause after the grayscale table. The SSD1320 uses byte columns 16–79.
`ProductPanel::tick` borrows the SPI transport for one refresh. The transfer
future must run to completion. A single task awaiting a full frame can spend
22–53 ms on the wire, even if a DMA implementation leaves the CPU available
for other tasks. Unchanged frames and brightness generate no transfers.

Seed `Controls::sample` with the initial mask. A held key must be released
before a new press is recognized. Pass each returned effect to
`ProductPanel::feedback` once. The control handler has already applied any
settings change. Only `take_plasma_toggle` signals a simulated auxiliary
change. The rear key cycles brightness. Holding it on Elite or the 4 family
requests the companion's commissioning flow. Holding the mode key toggles
the child lock. These are local UI choices and need physical verification.

On Smartmi the front key starts the unit or advances the mode. Holding it for
two seconds switches the unit off. Call `Controls::gesture` with validated
serial IDs. An incomplete byte sequence is still the transport's responsibility.
ID 1 returns to the main reading, ID 2 shows the filter estimate, and IDs 3
and 4 advance or reverse the mode cycle. Eight consecutive ID 5 frames switch
off the unit. Disabling gestures clears the pending count. There is no Manual
mode in this profile.

The host tests use synthetic state and recording transports. They verify the
startup packets and command ordering, identical visible pixels, input actions,
pairing and recovery. Hardware timing and optical appearance remain unverified.

```sh
cargo test --features panel-service/products -p display-core -p drv-ssd1327 -p drv-ssd1320 -p pairing-qr -p purifier-ui -p panel-service -p ui-3h -p link-service
```
