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

Run the host tests from the workspace with
`cargo test -p display-core -p drv-ssd1327 -p drv-ssd1320 -p pairing-qr -p purifier-ui -p panel-service -p ui-3h`.
