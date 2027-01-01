# OLED drivers and transport

All five [OLED profiles](../../apps/purifier/README.md) use the same 128 × 96 grayscale
frame. The [renderer](../../apps/purifier/oled.md) sees logical pixels. The board owns reset and
SPI2, and the controller driver translates a visible rectangle to RAM addresses.
The table describes the OLED profiles. All five run in simulation.
The [3H and 4 Pro](../../validation/units.md) have also run on hardware. Compatible command
sets alone cannot identify the controller on every panel revision.

## Board connections

SPI2 transmits 8-bit bytes on PB15 with PB13 as clock. PB12 selects the display
active low for each transfer. D/C is low for commands and high for pixels.
Reset is active low. The time column is the minimum wire time for **6144 pixel
bytes** at the configured clock, excluding commands, setup and scheduling.

| Product | Controller path | D/C | Reset | Mode | SPI clock | Frame | Transfer |
|---|---|---|---|---:|---:|---:|---|
| 3H (mb3) | SSD1327 | PB14 | PC6 | 0 | 3.5 MHz | 14.04 ms | DMA1 stream 4 |
| Elite (meb1) | SSD1327, offset before remap | PC6 | PB14 | 0 | 4.5 MHz | 10.92 ms | DMA1 stream 4 |
| 4 (mb5) | SSD1327, remap before offset | PB14 | PC6 | 0 | 4.5 MHz | 10.92 ms | DMA1 channel 5 |
| 4 Pro (vb4) | SSD1327, remap before offset | PC6 | PC7 | 0 | 4.5 MHz | 10.92 ms | DMA1 channel 5 |
| Smartmi (za1) | SSD1320 | PB14 | PC6 | 3 | 7.5 MHz | 6.55 ms | DMA1 channel 5 |

The [SPI resolver](../../../mcu/crates/bus-config/src/spi.rs) uses the fastest
available divider within the [controller timing limits](../../../mcu/crates/drivers/timing.rs)
and the selected pad limits. It checks the serial rise/fall bound at the
declared load. Only SCK and MOSI use faster pads. The resolver adds a
transition allowance for CS and D/C before rounding the control timings
to whole CPU cycles. See the [clock calculation](../../architecture/clock-tree.md#worked-example)
for the 3H example and the limits on each assembly. These are derived
rates. Edge timing and display recovery still require measurements.

Each board declares the initialization sequence and reset timing beside
the display connection. [DisplayWiring](../../../mcu/boards/purifier-boards/src/drivers/display.rs)
binds that sequence to one controller type. The 3H holds reset low for
1 ms and waits 10 ms after release. The other four use 10 ms low and 20 ms
after release. All five use the
[OLED transport](../../../mcu/boards/purifier-boards/src/drivers/oled.rs).
[Peripheral setup](../../../mcu/boards/purifier-boards/src/drivers/io.rs) selects
the bus configuration. DMA frees the CPU
during transmission. The display task awaits completion before reusing
the frame. Sensor and motor tasks can continue during a transfer.

The [3H board](../../boards/purifier/ac-m6-b01.md) has been observed with flex markings
`OEL1M6034FPC-A1-E` and `XL-C 19371`. J6 exposes no frame-sync signal.

## Framebuffer and addressing

[display-core](../../../mcu/crates/display-core/src/lib.rs) supplies `Framebuffer`,
`Window`, `Interface` and `Panel`. Each row has 64 bytes. Gray levels run from 0
to 15 and the left pixel occupies the high nibble. Drawing operations clip to
the visible area. `Window::from_pixels` rounds the horizontal bounds outward
to pixel pairs. A narrow transfer includes the existing neighbor pixel and
writes one segment per row. A full-width band is contiguous.

| Driver | Column command for a full frame | Row command | Visible byte columns |
|---|---|---|---|
| [SSD1327](../../../mcu/crates/drivers/ssd1327/src/lib.rs) and [variants](../../../mcu/crates/drivers/ssd1327/src/variant.rs) | `15 00 3F` | `75 00 5F` | 0–63 |
| [SSD1320](../../../mcu/crates/drivers/ssd1320/src/lib.rs) | `21 10 4F` | `22 00 5F` | 16–79 |

Both endpoints are inclusive. Smartmi adds 16 to each byte column, leaving the
frame and the renderer unchanged. The tables and sequences below use hexadecimal.

## Controller startup

The SSD1327 paths share the prefix `AE`, `15 00 3F`, `75 00 5F`, `81 80`,
`A1 00`. This turns the panel off, selects the visible window, sets the initial
contrast and starts at line zero.

| Step | 3H | Elite | 4 and 4 Pro |
|---|---|---|---|
| Remap and display offset | `A0 42`, `A2 60` | `A2 60`, `A0 42` | `A0 42`, `A2 60` |
| Normal display, multiplex, supply, phase | `A4`, `A8 5F`, `AB 01`, `B1 A2` | Same | Same |
| Oscillator | `B3 F0` | `B3 00` | `B3 00` |
| Precharge, VCOMH, function selection | `B6 04`, `BE 05`, `D5 62` | Same | Same |
| Grayscale | `B9` linear table | `B8` table below | Same as Elite |
| Finish | Clear 96 rows, remain off | Wait 10 ms, `AF`, `CB` | Wait 10 ms, `AF`, `CB`, wait 1 ms |

The 3H raises the oscillator setting to reduce camera banding. After its 16
configuration commands it selects the full window again and sends 96 black rows.
The first visible frame precedes display enable. Elite and the 4 family issue
18 command transfers, including `B8 02 04 07 0B 0F 13 17 1C 20 25 2A 2F 35 3A 3F`.
The board implements `Interface::delay_ms` for these timed sequences.

Smartmi uses horizontal addressing. Its 25 startup transfers consist of these
21 command groups, the two full-frame window commands again, one 6144-byte black
frame and `AF`. The driver reuses the caller's framebuffer for the clear.

```text
FD 12 | AE | 20 00 | 21 10 4F | 22 00 5F | 25 00 | A1 | A2 00
A4 | A6 | A8 5F | AD 10 | 81 AF | BC 1E | C0 | D3 80 | D5 11
D9 72 | DA 32 | DB 20 | BF
```

## Brightness and recovery

All drivers send `AE` for Off. The [UI](../../apps/purifier/oled.md) selects the effective level
for the top layer. The command order for an enabled display depends on the panel.

| Product | Dim | Bright |
|---|---|---|
| 3H | `81 10`, `AF` | `81 80`, `AF` |
| Elite | `AF`, `81 40` | `AF`, `81 FF` |
| 4 and 4 Pro | `AF`, `81 10` | `AF`, `81 80` |
| Smartmi | `AF`, `81 50`, `A4` | `AF`, `81 FF`, `A4` |

[Screen](../../../mcu/crates/ui/src/panel/screen.rs) hashes each band of eight
rendered rows with 32-bit FNV-1a and sends the rows from the first to the last
band that changed. The display task waits for DMA completion. An unchanged frame can still need a contrast change. Switching off
invalidates the hashes, so waking sends a whole fresh frame before the brightness
commands. On a transfer error the
service schedules reinitialization after 1 s. The SPI transport releases
chip select even on cancellation. At the 100 ms timeout it also clears the
transmit DMA request and disables SPI2. Input and pairing expiry continue
during the pause. A disconnected panel can stay dark without reporting any error
on this transmit-only bus.

[Panel tests](../../../mcu/crates/ui/tests/product_screen.rs) check the command
order, frame contents, contrast transitions, key handling during a suspended
transfer and the first retry at 1000 ms. The [display suite](../../../sim/cortexsim/tests/display.rs)
compares a pairing page on all five boards and checks that cancellation
and expiry dismiss the QR code. The [window overlay](../../../sim/cortexsim/tests/display/oled_frames.rs)
and [model-specific images](../../../sim/cortexsim/tests/display/panel_and_lights.rs)
exercise the board paths. Wire timing and optical appearance need
physical measurements.
