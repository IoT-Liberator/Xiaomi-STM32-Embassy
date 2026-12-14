# OLED user interface

[Browse the screen gallery and animations](UI_GALLERY.md) · [Panel actions](PANEL_INPUT.md) · [OLED drivers](DRIVER_OLED.md)

The [shared renderer](../mcu/crates/ui/src/ui.rs) draws into one 128 × 96
frame with 16 gray levels. `Ui::render` returns the brightness for the
visible layer. The [panel service](../mcu/crates/panel-service/README.md)
sends changed frames and handles display recovery. All five profiles use
the same drawing code.

## Product differences

[Profile](../mcu/crates/ui/src/profile.rs) derives the mode list and Favorite
labels from the controller's available speeds. Only the 3H profile draws the
touch and back-button instructions on the fault and door pages.

| Product | Manual levels | Favorite indices | Display unit property | Input path |
|---|---|---|---|---|
| 3H (mb3) | 1–3 | 0–14 | `15:12`, 0 °C or 1 °F | Touch and back button, timed holds, combinations and confirmation prompts |
| Elite (meb1) | 1–3 | 0–14 | `15:1`, 1 °C or 2 °F | Four I²C keys |
| 4 (mb5) | 1–3 | 0–11 | `14:1`, 1 °C or 2 °F | Three GPIO keys |
| 4 Pro (vb4) | 1–3 | 0–11 | `14:1`, 1 °C or 2 °F | Three GPIO keys |
| Smartmi (za1) | None | 0–14 | `16:1`, 1 °C or 2 °F | Two GPIO keys and serial gestures |

The [child-lock notice](UI_GALLERY.md#filter-and-alerts) still displays
the 3H two-key unlock instruction on all five boards. See [the controls for
the four simulated boards](PANEL_INPUT.md#shared-rules-for-the-four-simulated-boards)
for the applicable unlock method.

The [3H settings](MIIO_PARITY.md#3h-v17-compatibility) apply unit changes
only when the country setting is 1. Among the four simulated boards, [storage](../mcu/apps/app-purifier/src/storage.rs)
persists the display unit on 4 and 4 Pro. Elite and Smartmi keep it in RAM.

The [3H control task](../mcu/apps/app-3h/src/control.rs) publishes status
and requests through a mailbox. The [display task](../mcu/apps/app-3h/src/oled.rs)
wakes after 100 ms or sooner on a key edge or mailbox change. On the other
four boards [app-purifier](../mcu/apps/app-purifier/src/main.rs) refreshes in
its main loop, scheduling the next refresh 50 ms after completion. It includes
the upper grille contact in the open-door display on 4 and 4 Pro.

## Layer order and brightness

The highest applicable row wins.

| Layer | Visible condition | Effective brightness |
|---|---|---|
| Update | MCU update hold or host network state `updating` | Setting, or Bright if Off |
| Feedback | Mode list, brightness, hold ring, confirmation or notice | Setting, or Dim if Off |
| Fault | Latched fan stop, shown as fault 1 | Setting, or Bright if Off |
| Door | Open filter door or monitored grille | Setting, or Bright if Off |
| Pairing | Active QR or manual-code page | Bright |
| Boot | First 2 s after `Ui::boot` | Bright |
| Main | Otherwise | Off without power. In Sleep or with brightness Off, dark except during a local wake |

A local input wakes the main screen for 10 s while powered. If the setting
is Off, the wake level is Dim. After 5 min without local input, Bright drops
to Dim on the main and feedback layers. Network changes do not wake the
screen. To reduce burn-in, the lit image shifts among eight positions every
2 min, up to 2 px from center. Pairing pages remain stationary.

Mode and brightness feedback last 2 s. See the [animated hold examples](UI_GALLERY.md#animated-gestures).
The [3H gesture engine](../mcu/crates/ui-3h/src/input.rs)
updates hold rings with elapsed time. The two-key factory reset countdown
runs from the 5 s commissioning threshold to the 15 s reset threshold.
Filter reset and fan restart each display a 5 s confirmation prompt.

## Main screen

The [main screen](UI_GALLERY.md#readings) combines mode, child lock, Wi-Fi,
PM2.5, a four-band air-quality
bar, temperature and relative humidity. The bar uses boundaries of 35, 75
and 150 µg/m³ with 3 µg/m³ hysteresis. It is independent of the product's
[fan speed profile](PURIFIER_PROFILES.md). Temperature is converted from
tenths of a degree Celsius and rounded once to whole degrees in the chosen
unit. Humidity is rounded to a whole percent.

The Wi-Fi icon blinks at 1 Hz during commissioning (`uap`) and 0.25 Hz while
connecting (`offline`). A local connection (`local`) uses gray and a cloud
connection (`cloud`) uses white. Unknown, `unprov`, `stop` and `updating`
states hide the icon.

## Pairing and identify

The host can [show a pairing code or mark an open window](MIIO_EXTENSIONS.md#4-pairing-and-window-timer)
on all five displays. A timer-only request places a Matter mark and the
remaining minutes and seconds between temperature and humidity. It follows
main-screen brightness. A full pairing request replaces that indicator with
a QR and a countdown. A transition into fault or door-open state removes
the code and dismisses incompatible feedback. A timer-only indicator can
return with the main screen while its time remains.

The [pairing layout](../mcu/crates/ui/src/screens.rs) groups 11 digits as
4–4–3 beside the QR. The large-code page uses 4–3–4 or, for 21 digits,
7–7–7. A short touch on 3H or a rear-key hold on Elite, 4 or 4 Pro switches
pages. Smartmi can show the QR and the 11-digit form. It has no local page
switch for the 21-digit form.

[Identify](MIIO_EXTENSIONS.md#4a-identify) alternates 500 ms Bright and 500 ms
Off over main, feedback and boot, even when power is off. Update, fault, door
and pairing keep their own brightness. Only 3H drives a [buzzer](DRIVER_BUZZER.md).
Expiration and dismissal are processed even while the display bus is offline.

## Update progress

The [gallery](UI_GALLERY.md#update-progress) compares the original 3H update
notice with the Rust screen at 42%. All five applications accept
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

[UpdateProgress](../mcu/crates/miio-device/src/progress.rs) retains the last
and highest step across intervening network states and a host restart. When
the update screen returns, it draws the highest step. Without a percentage in
the session the bar is empty. A lower value after a step in 51–99 sets the
regression flag. Only the 3H [runtime](../mcu/crates/purifier-runtime/src/lib.rs)
uses that flag to hold the AQI LED red. Duplicates do not set it. Zero, 100
or MCU reset clears it. The next value after 100 starts a new session.

The MCU's own `down update_fw` hold shows the update page without a percentage.
Only 3H implements the [bootloader handover](UPDATE_ENTRY.md).

## Drawing and tests

The [asset generator](../mcu/crates/ui-3h/assets/gen.py) uses Inter
([font license](../mcu/crates/ui-3h/assets/LICENSE-OFL-copyright.txt)) with
FreeType light hinting. Curved shapes are drawn at 8× and averaged into
4-bit coverage. The ring uses integer arithmetic on precomputed angle spans.
White text and frames use level 15, secondary marks use 8–11 and antialias
coverage uses gamma near 0.6. The firmware compiles the committed
[tables](../mcu/crates/ui/src/assets.rs) without running Python. The generator
also reads the [16 × 16 Matter mark](../mcu/crates/ui-3h/assets/matter-logo-16.png)
for pairing displays.

[QR encoding](../mcu/crates/pairing-qr/src/lib.rs) first tries version 1-L
at 3 px per module, then version 2-M at 2 px. The QR has dark modules on a
white field with a 4 px margin. Oversized payloads are refused.

The [pixel comparisons](../mcu/crates/ui-3h/tests/golden.rs) check the
[reference frames](../sim/renode/golden/ui/). [Profile tests](../mcu/crates/ui/tests/profile.rs)
cover available labels and hints. [Renode](../sim/renode/tests/display.robot)
captures the 3H display through the controller model. The [four-product suite](../sim/renode/tests/products.robot)
exercises the simulated ports.
