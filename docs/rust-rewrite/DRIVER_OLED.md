# OLED panel driver (SSD1327)

Code: `mcu/crates/drivers/ssd1327` (`drv-ssd1327`, no_std, host-tested), the lines in `board-3h`
(`OledBus`), the task in `app-3h/src/oled.rs`. Simulation: `sim/renode/models/Ssd1327Model.cs`,
`sim/renode/tests/display.robot`.

## Hardware

The 3H's panel module carries two markings on its flex cable: `OEL1M6034FPC-A1-E` and
`XL-C 19371` (read on the owner's unit, 2026-12-09).

| Signal | Pin | Notes |
|---|---|---|
| SCK | PB13 | SPI2, AF5 |
| MOSI | PB15 | SPI2, AF5; no MISO |
| D/C | PB14 | high for data |
| CS | PB12 | low while a transfer runs |
| Reset | PC6 | low at start-up, released by the task |

SPI2 runs as master, mode 0, 8 bits, transmit only, at 7 MHz (PCLK1 / 4), as stock. The transfer
is blocking: the pinned simulator has no transmit DMA request for SPI2. A full frame is 6144 bytes,
about 7 ms at that rate. Moving it to DMA1 stream 4 is a later change once the simulator models
the request.

Panel module: the OLED flex cable (FPC) is printed `OEL1M6034FPC-A1-E` and `XL-C 19371`
(recorded 2026-12-09). A matching datasheet would establish the panel
lifetime and grayscale data.

## Controller set-up

The controller holds 128×128 pixels at 4 bits; the panel shows 96 rows. Two pixels share a byte,
the left one in the high nibble. Start-up sequence, with the display off:

| Command | Parameters | Meaning |
|---|---|---|
| `AE` | – | display off |
| `15` | `00 3F` | column window, all 64 byte columns |
| `75` | `00 5F` | row window, 96 rows |
| `81` | `80` | contrast (bright) |
| `A1` | `00` | start line 0 |
| `A0` | `42` | remap: nibble remap, COM split odd/even |
| `A2` | `60` | display offset 96 |
| `A4` | – | normal display |
| `A8` | `5F` | multiplex 96 |
| `AB` | `01` | internal VDD |
| `B1` | `A2` | phase length |
| `B3` | `F0` | divide ratio 1, oscillator at its highest setting (stock `00`, the lowest) |
| `B6` | `04` | second precharge |
| `BE` | `05` | VCOMH |
| `D5` | `62` | function selection B |
| `B9` | – | default linear grayscale table |

The values are those of stock, except `B3` and the grayscale table. `B3 F0` raises the frame rate
(Fosc / (D × K × 96); with stock `00` about 595 kHz / (42 × 96) ≈ 150 Hz), so a phone camera shows
fewer scan bands; the owner accepted the power cost (2026-12-09). The datasheet gives Fosc only for
setting 0. The FR pin (RAM write sync) is not on J6, so writes cannot follow it. For the grayscale table: stock sends a custom table that the
panel does not apply, so the default table looks the same. Then a black frame is written. The
display is switched on only by the first brightness setting.

Reset: PC6 low 1 ms, high, 10 ms before the first command. PROVISIONAL: well above the controller's
minimum, to be confirmed on the bench.

## Brightness and power

| Purifier | Brightness setting | Panel |
|---|---|---|
| off | any | off (`AE`) |
| on | 0 | off (`AE`) |
| on | 1 | `81 10`, `AF` (dim, stock contrast) |
| on | 2 | `81 80`, `AF` (bright, as stock) |

Since the UI slice the panel follows the brightness that `ui-3h` returns for the top layer
(UI_OLED.md): the pairing code, fault, door and update screens light the panel by themselves. A
brightness change alone never resends the frame.

## Errors

A transfer error sets the panel up again after 1 s (log every power of two). A missing panel on
the bench board therefore costs one attempt per second. The SPI peripheral itself reports no error
for a missing panel, so in practice the panel is simply dark.

## Framebuffer

`Framebuffer` is one 128×96 frame in the controller's byte order (6144 bytes): `set`, `get`,
`clear`, `fill_rect`, and `blit` of 4-bit pixmaps, all clipped to the frame. Gray levels are 0–15;
larger values are clamped. The UI (OLED UI specification) draws into it and sends it with `flush`.

## Not done here

- Transmit DMA.

The UI (screens, fonts, QR, layers, burn-in protection) is in [UI_OLED.md](UI_OLED.md).
