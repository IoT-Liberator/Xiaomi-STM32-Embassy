# OLED UI

Code: `mcu/crates/ui-3h` (no_std, no heap, no `unsafe`, host-tested), the task in
`app-3h/src/oled.rs`, the status it draws in `app-3h/src/control.rs` (`ui_status`), the pairing
code in `link-service` (`ShowQr`/`HideQr`, `Front::take_qr`, `Front::net_ui`). Panel driver:
[DRIVER_OLED.md](DRIVER_OLED.md). Screens and behaviour follow the OLED UI specification; the
gestures that open the feedback screens are the input specification's and come with the input
slice.

## Layers

`Ui::render(now, &Status, &mut Framebuffer)` draws the top layer and returns the brightness.
Order, top first:

| Layer | Shown while | Brightness |
|---|---|---|
| Update | `Status.update` is set (or the network state is Updating) | setting; Bright when the setting is Off |
| Feedback (`Overlay`) | a mode list, brightness, hold ring, confirm or note is up | setting; Dim when the setting is Off |
| Fault | `Status.fault` is set | setting; Bright when the setting is Off |
| Door | the filter door is open | setting; Bright when the setting is Off |
| Pairing QR | a `ShowQr` is active | Bright |
| Boot | 2 s after start | Bright |
| Main | otherwise | Off when powered off, even after a touch (readings still go out over the link). In Sleep or with the setting Off: Off unless woken (10 s after a local input). Otherwise the setting |

- A window opened without a code (91:20 with the timeout alone) is no layer: the main screen
  carries the Matter mark and the time left (m:ss) at the bottom centre, between temperature
  and humidity, under the usual brightness rules. A fault or the door hides it with the main
  screen; it returns while its time lasts. A code and the mark replace each other.
- Identify (91:21, MIIO_EXTENSIONS.md §4a) is no layer either: for its time the panel blinks
  (`IDENTIFY_BLINK_MS` 500 ms lit at Bright, 500 ms Off) over the main, feedback and boot
  screens, whatever the setting, Sleep or power say. Update, fault, door and the QR page keep
  their own brightness. The control task chirps once when it starts, even with the buzzer off.
- A fault or door rising edge removes the pairing code for good (it comes back only with a new
  `ShowQr`) and closes feedback that does not belong on those screens.
- The QR page and the code page alternate on request (`toggle_qr_page`, for the input slice).
- Bright drops to Dim after 5 min without a local input; update, fault and door do not dim.
- Burn-in: every 2 min the whole frame moves to the next of 8 offsets on a circle of radius
  2 px. Not during the QR (it must stay scannable).
- Blinking network icon: 1 Hz while commissioning, 0.25 Hz while connecting.
- PM2.5 band bar: edges 35, 75 and 150 µg/m³ with 3 µg/m³ hysteresis.
- Temperature in the unit of MIIO 15:12 (kept in the EEPROM, so it holds after a restart): °C, or °F when it is 1,
  converted from tenths of °C and rounded once. The `F` glyph of `REGULAR_9` was rendered from Inter 3.019 (the 4.0
  files were not at hand); `gen.py` lists it, so a regeneration from Inter 4.0 replaces it. Golden `main_fahrenheit`.
- Network changes redraw the screen but never wake the panel.

Network state: from `MIIO_net_change` (`unprov`, `uap`, `offline`, `local`, `cloud`,
`updating`).

### Update progress

`down MIIO_net_change updating <percent>` extends the stock line with a whole percentage,
0–100 in plain digits; anything else after `updating` makes the line unknown, and the stock
line without a value still means `updating`. The ESP32 reports steps, never an estimate, and
the MCU infers nothing from a timer or from silence on the UART:

| Value | Step |
|---|---|
| 0–49 | writing the image (0 is the explicit start of a new update) |
| 50 | writing ended, before the restart |
| 51–99 | diagnostic steps after the restart |
| 100 | the start-up checks confirmed the new image |

`miio_device::UpdateProgress` keeps the last value and the highest one of the session. The
update screen draws the highest (the bar and the percentage), across a restart of the ESP32,
network states in between; with no value in the session the bar stays
empty. A value strictly below the previous one, when the previous one was a boot step
(51–99), lights the red AQI LED for the rest of the session, whatever the power and
brightness; a duplicate does not. 0 or 100 ends the session and gives the LED back to the
air quality; after 100 the next value starts a new session. A restart of the STM32 forgets it.

## Drawing

- Fonts: Inter 4.0 (SIL Open Font License, `assets/LICENSE-OFL-copyright.txt`), ExtraLight to
  Medium, 8 to 42 px, rendered at build time by `assets/gen.py` with the FreeType autohinter
  (light) into 4-bit glyphs. Only the characters of the strings each size draws are kept; a test
  checks that every drawn string has its glyphs.
- Shapes (frames, icons, logos, the hold ring) are drawn at 8× and averaged down to 4 bits by
  the same script. The ring has a per-pixel angular span table, so filling it needs only integer
  arithmetic; its round ends light only track pixels.
- The generated `src/assets.rs` (about 38 KB of tables) is committed; the firmware build does
  not run Python. Re-run `gen.py` after changing a font, size, string or shape.
- QR: `qrcodegen-no-heap` 1.8.1 (MIT). Version 1-L at 3 px a module when the payload fits,
  otherwise 2-M at 2 px, otherwise refused (`TooLarge`). Dark modules on a white box with a
  4 px quiet zone; the rest of the pairing page is black with the code column drawn light. On
  the bench the iPhone camera read it at once, and the dark page shows burn-in less.
- The Matter logo on the pairing screen is the CSA mark. Using it on a product that is not
  certified is the owner's decision.

## Pairing code (S10)

The code arrives as a write of 91:20, `"<timeout_s>,<manual>,<payload>"`
([MIIO_EXTENSIONS.md](../MIIO_EXTENSIONS.md)); `""` hides it. `link_service::qr::parse` answers -4005
for a timeout of 0 or over 900 s, a manual code that is not 11 or 21 digits, or a payload that
does not fit the QR the screen draws. The code is copied into fixed RAM buffers, never logged (its
`Debug` prints only the timeout), and wiped on the empty write, on expiry and when the host stops
answering (service 91 disarmed). Bit 0 of 91:2 advertises it. `"<timeout_s>"` alone marks a
window without a code (bit 5, value 32, of 91:2); `""`, expiry and disarming remove it too.

## Task

The display task wakes every 100 ms or when the control task publishes something, renders, and
sends the frame only if its hash changed. A dark frame switches the panel off first; a fresh
frame is sent before the panel comes on.

## Tests

- `cargo test -p ui-3h`: every screen against its golden PNG in `sim/renode/golden/ui/`, pixel
  for pixel (54 scenes); layer order, brightness rules, timers, QR versions and refusals, glyph
  coverage; property tests for the ring and for any main status. `UI_GOLDEN_UPDATE=1` rewrites
  the goldens; review the images before committing them.
- `link-service` tests: `ShowQr` checks and refusals, hide on request, new session, upgrade and
  fallback; the MIIO network states.
- Renode `display.robot`: the boot screen and the pairing screen captured from the simulated
  panel match their goldens exactly; a `ShowQr` of another session is refused; the panel
  follows power and brightness; identify chirps once and blinks a panel dark by setting, ends on
  time and on 0.

## Not done here

- Fault codes: the fault screen shows the latched stop as code 1.
- Bench (2026-12-04): with the mockup gray levels and raw antialias coverage the screen looked far
  dimmer than stock at the same contrast, because the panel's linear gray table turns mid grays into
  a small share of white's light. Text, values and frames are now white (15), secondary marks 8–11,
  antialias coverage goes through a gamma of about 0.6, and dim uses stock's contrast `0x10`.
