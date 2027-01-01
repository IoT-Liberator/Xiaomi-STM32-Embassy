# OLED user interface

[Display walkthrough](../../gallery/walkthrough/README.md) · [Xiaomi comparison](../../gallery/comparison/README.md) · [Panel actions](controls.md) · [OLED drivers](../../drivers/displays/oled.md)

The [shared renderer](../../../mcu/crates/ui/src/ui.rs) draws into one 128 × 96
frame with 16 gray levels. `Ui::render` returns the brightness for the
visible layer. The [panel service](../../../mcu/crates/ui/PANEL.md)
sends the changed region over SPI2 DMA and handles display recovery. All five OLED profiles use
the same drawing code.

## Product differences

[Profile](../../../mcu/crates/ui/src/profile.rs) selects modes and
[pictures](../../../mcu/crates/ui/src/art.rs). The
[panel](../../../mcu/crates/ui/src/panel/product.rs) derives treatment icons
from the fitted stages and the requests for the current mode. The active
sensor supplies the bar reading. An image links only the pictures for its enclosure.

| Product | Function icons | Pictures |
|---|---|---|
| 3H (mb3) | None | Fan, filter door |
| 4 (mb5) | Ionizer | Fan, filter door, top cover |
| 4 Pro (vb4) | Ionizer | Fan, filter door, top cover |
| Elite (meb1) | Plasma, UV | Fan, top cover |
| Smartmi (za1) | None | Fan, filter door |

| Product | Manual levels | Favorite indices | Display unit property | Input path |
|---|---|---|---|---|
| 3H (mb3) | 1–3 | 0–14 | `15:12`, 0 °C or 1 °F | Touch and back button, timed holds, combinations and confirmation prompts |
| Elite (meb1) | 1–3 | 0–14 | `15:1`, 1 °C or 2 °F | Four I²C keys |
| 4 (mb5) | 1–3 | 0–11 | `14:1`, 1 °C or 2 °F | Three GPIO keys |
| 4 Pro (vb4) | 1–3 | 0–11 | `14:1`, 1 °C or 2 °F | Three GPIO keys |
| Smartmi (za1) | None | 0–14 | `16:1`, 1 °C or 2 °F | Two GPIO keys and serial gestures |

The [3H settings](../../protocols/miio/properties.md#3h-v17-compatibility) apply unit changes
only when the country setting is 1. On the other four, [storage](../../../mcu/apps/purifier/src/storage/settings.rs)
persists the display unit on 4 and 4 Pro. Elite and Smartmi keep it in RAM.

The [shared control task](../../../mcu/apps/purifier/src/runtime/control.rs) orders
panel requests, link commands and sensor updates on all five OLED profiles.
Its [panel](../../../mcu/apps/purifier/src/ui/panel.rs) applies timestamped inputs,
then publishes a full snapshot every 50 ms and sooner on local actions,
contact transitions or an MCU update hold change. This gives a 20 Hz target
for animations. At the slowest [SPI clock](../../drivers/displays/oled.md#board-connections)
(3.5 MHz on the 3H), the 6,144-byte payload takes 14.04 ms before
commands and scheduling overhead. If updates overlap, the
[display task](../../../mcu/apps/purifier/src/ui/display.rs) takes the latest
snapshot when DMA finishes. It owns the only framebuffer and transfer
history. Gesture timing follows sample timestamps on every board.

During boot only, [Screen](../../../mcu/crates/ui/src/panel/screen.rs) leaves
100 ms after a completed logo transfer before drawing the next logo frame.
This gives the verified EEPROM read time to run. Status changes and alerts
bypass that delay. The [screen tests](../../../mcu/crates/ui/tests/screen.rs)
exercise both cases.
On 4 and 4 Pro the upper grille contact selects the picture of the open cover.

## Layer order and brightness

The highest applicable row wins.

| Layer | Visible condition | Effective brightness |
|---|---|---|
| Update | MCU update hold or host network state `updating` | Setting, or Bright if Off |
| Feedback | New mode or brightness, hold ring, confirmation or notice | Setting, or Dim if Off |
| Fault | Latched fan stop | Setting, or Bright if Off |
| Door | Open filter door or monitored grille | Setting, or Bright if Off |
| Pairing | Active QR or manual-code page | Bright |
| Boot | First 3.4 s after `Ui::boot` | Bright |
| Main | Otherwise | Off without power. In Sleep or with brightness Off, dark except during a local wake |

A local input wakes the main screen for 10 s while powered. If the setting
is Off, the wake level is Dim. After 5 min without local input, Bright drops
to Dim on the main and feedback layers. Network changes do not wake the
screen. To reduce burn-in, the lit image moves through eight positions, one
every 2 min, up to 2 px from its place. Each keeps the main screen whole. Pairing
pages remain stationary.

The boot logo brightens for 1 s, then its ring turns once every 1.2 s. The
filter follows it: a power-on at the unit shows the remaining life for 3 s when
it is known. A power-on over the network does not.

Mode and brightness feedback last 2 s. See the [animated hold examples](../../gallery/walkthrough/README.md#animated-gestures).
The [gesture engine](../../../mcu/crates/ui/src/keys/panel/held.rs)
updates hold rings with elapsed time. On 3H the two-key factory reset countdown
runs from the 5 s commissioning threshold to the 15 s reset threshold.
Filter reset and fan restart each wait 5 s for a confirming touch, with the
same picture as the hold and a ring that empties.

Alerts have no text. The picture fills the screen and the warning triangle has
one place, on a black edge 1 px wide. An unread filter tag has a question mark,
everything else an exclamation mark.

## Main screen

The [main screen](../../gallery/walkthrough/README.md#readings) has PM2.5 in large digits, a bar of
four segments, and below the line temperature, relative humidity, Wi-Fi and the
symbol of the mode. The icons beside PM2.5 show child lock and the
[treatment requests](../../../mcu/crates/link-service/src/host_link.rs) for
ionization, plasma or UV. The [interlocks](../../../mcu/apps/purifier/src/lib.rs)
can still hold those outputs off. Dashes replace the PM2.5 digits when
PM2.5 is unavailable. The [local bar](../../../mcu/crates/ui/src/panel/product.rs)
uses the first available reading among the H44 coarse index, the local gas
index, H42 PM10 and PM2.5. It disappears when none is available. The
[numeric PM10 field](../../protocols/service-91/README.md#particle-readings) stays separate.
A valid particle frame clears the previous COARSE or PM10 value when it
lacks that channel.

An opted-in [cooperative Auto session](../../protocols/service-91/external-air.md#selection-resources-and-verification)
can show effective PM2.5 and the source that determines Auto demand.
When an external sensor sets the request, the [Auto view](../../../mcu/crates/ui/src/panel/sources.rs)
selects the winning pollutant for the bar. When gas wins, local or external,
the [gas demand bar](../../gallery/walkthrough/sensors.md#gas-readings-and-auto)
shows the requested speed as a fraction of the allowed maximum. The
ordinary sensor properties continue to report local measurements.

| Bar | Segments 1–4 |
|---|---|
| PM2.5 | Up to 35, 75, 150 µg/m³ and above, with 3 µg/m³ hysteresis |
| PM10 | Up to 35, 75, 150 µg/m³ and above |
| COARSE | [Coarse index](../../drivers/sensors/particles.md#h44-secondary-channel) up to 8, 24, 41 and above |
| TVOC, local index | [Gas index](../../../mcu/crates/product-inputs/src/gas.rs) up to 60, 300, 400 and above |
| TVOC, gas driving Auto | Up to 25%, 50%, 75% and 100% of the speed ceiling, before ramping |

These four-segment boundaries are specific to the OLED. Lamps and filter
wear use [local air quality](../../protocols/miio/properties.md#additional-product-properties).
The [Auto presets](auto-curve.md#anchored-response) interpolate between six speed
targets. [Custom](auto-curve.md#custom-response) uses one quintic Bézier for PM2.5.
[TempUnit](../../../mcu/crates/ui/src/screens/view.rs) converts tenths of a degree
Celsius to the selected unit, then rounds once to whole degrees. Half degrees
round away from zero. Humidity is rounded to a whole percent.

| Host network state | Wi-Fi icon |
|---|---|
| `unprov` | Gray with an exclamation mark |
| `uap` | Blinks, 0.4 s on and 1.2 s off |
| `offline` | Arcs light up in turn, 1.6 s a round |
| `local` | Gray |
| `cloud` | White |
| Unknown, `stop`, `updating` | Hidden |

## Pairing and identify

The host can [show a pairing code or mark an open window](../../protocols/service-91/README.md#4-pairing-and-window-timer)
on all five displays. A timer-only request puts a Matter mark in place
of the Wi-Fi icon and the remaining minutes and seconds above the bar. It follows
main-screen brightness. A full pairing request replaces that indicator with
a QR and a countdown. A transition into fault or door-open state removes
the code and dismisses incompatible feedback. A timer-only indicator can
return with the main screen while its time remains.

The [pairing layout](../../../mcu/crates/ui/src/screens/pairing.rs) is dark on white, as phone
cameras expect a QR. Both pages group 11 digits as 4–3–4. The large-code page
shows 21 digits as 7–7–7. A short touch on 3H or a rear-key hold on Elite, 4 or 4 Pro switches
pages. Smartmi can show the QR and the 11-digit form. It has no local page
switch for the 21-digit form.

[Identify](../../protocols/service-91/README.md#4a-identify) blinks a Matter mark in a ring, 500 ms
Bright and 500 ms Off, over main, feedback and boot, even when power is off. Update, fault, door
and pairing keep their own brightness. All five OLED models request a [chirp](../../drivers/inputs/buzzer.md) at the start.
Expiration and dismissal are processed even while the display bus is offline.

## Update progress

The [3H comparison](../../gallery/comparison/3h.md#original-update-notice) shows the
original notice. The [walkthrough](../../gallery/walkthrough/README.md#update-progress) shows
the current screen with and without a percentage. All five boards accept
`down MIIO_net_change updating` with or without
a percentage. The extension adds a progress bar and numeric percentage to
the host update screen. Only decimal digits from 0 to 100 are accepted.
The MCU displays reported steps without estimating progress from elapsed time.

| Value | Host operation |
|---|---|
| 0–49 | Write the image. Zero explicitly starts a new session |
| 50 | Writing complete, restart pending |
| 51–99 | Startup diagnostics after restart |
| 100 | New image confirmed |

[UpdateProgress](../../../mcu/crates/miio-device/src/progress.rs) retains the last
and highest step across intervening network states and a host restart. When
the update screen returns, it draws the highest step. Without a percentage in
the session it shows an empty outline with no number. A lower value after a step in 51–99
sets the regression flag. The [indicator output](../../../mcu/apps/purifier/src/outputs/lights.rs)
uses the brightest high-pollution colour of each OLED panel's air lamps,
including in standby. This warning leaves key lighting, display brightness,
measurements, fan demand and operating mode unchanged. Open contacts, a
latched motor fault, pending settings and an MCU update hold take priority.
The [simulator](../../../sim/cortexsim/tests/update/radio_progress.rs) checks PWM
duty on the routed pins. Confirm the visible colour on the hardware.
Duplicates do not set the flag. Zero, 100
or MCU reset clears it. The next value after 100 starts a new session.

The MCU's own `down update_fw` hold shows the update page without a percentage.
The [controller update path](../../firmware/update-entry.md) depends on the board. The 3H,
4, 4 Pro and Smartmi request the original loader. Elite receives the file in
the application before requesting installation.

## Drawing and tests

The [asset generator](../../../mcu/crates/ui/assets/README.md) writes the committed
[glyphs and icons](../../../mcu/crates/ui/src/assets.rs) and the
[pictures of each model](../../../mcu/crates/ui/src/art.rs). The firmware build does
not run it. The Rust host tool needs FreeType and the Inter font files.

```sh
cargo run --manifest-path mcu/crates/ui/assets/Cargo.toml --release --locked -- FONT_FOLDER
```

- **Glyphs** come from Inter ([font license](../../../mcu/crates/ui/assets/LICENSE-OFL-copyright.txt))
  at whole-pixel positions. The [font generator](../../../mcu/crates/ui/assets/src/fonts.rs)
  uses FreeType Normal autohinting for the 11 px labels to align vertical stems.
  All other sizes retain Light hinting. Both use grayscale antialiasing.
  A, ~ and the heart of the mode symbols are glyphs too.
- **Icons and pictures** are drawings of this project. The
  [purifiers](../../../mcu/crates/ui/assets/devices/) are editable high-resolution silhouettes and the
  [filter](../../../mcu/crates/ui/assets/src/filter.rs) is ray-marched. The Matter mark
  and the boot logo are images beside the generator.
- **Edges** repeat exactly. The sides of the warning triangle rise 2 px for each
  pixel across, and the bar through everything that is off or reset lies at 45°
  with a black gap on both sides.
- **Storage** is 4 bits a pixel, as runs of equal gray where that is shorter.
- **Rings** are the only shapes antialiased while running, in
  [integer arithmetic](../../../mcu/crates/ui/src/ring.rs).

White text and symbols use level 15 and secondary marks 4–13. Coverage goes to the
panel unchanged, as in the original firmware.

[QR encoding](../../../mcu/crates/pairing-qr/src/lib.rs) first tries version 1-L
at 3 px per module, then version 2-M at 2 px, with at least 12 px of white
around it. Oversized payloads are refused.

The [pixel comparisons](../../../mcu/crates/ui/tests/golden.rs) check the
[reference frames](../../../sim/golden/ui/) of all five models.
`UI_GOLDEN_UPDATE=1 cargo test -p purifier-ui --test golden` rewrites them.
[Profile tests](../../../mcu/crates/ui/tests/profile.rs) cover the mode list and the
pictures. In simulation the [3H](../../../sim/cortexsim/tests/display/oled_frames.rs) and
[the other four](../../../sim/cortexsim/tests/display/panel_and_lights.rs) are compared with the same
frames as they reach the panel.
