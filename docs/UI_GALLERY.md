# OLED gallery

[Board comparison](PURIFIER_PROFILES.md) · [Display driver](DRIVER_OLED.md) · [How to use the buttons](PANEL_INPUT.md) · [Rendering details](UI_OLED.md)

These are **128 × 96 pixel display frames** from the Mi Air Purifier 3H. The
original screens of the 4, 4 Pro, Elite and Smartmi are [further down](#original-screens-on-the-other-models).
The left column shows Xiaomi firmware 0017 in an emulator. The right
column shows the 3H Rust renderer for the same reading or the corresponding task. Images are enlarged
for reading. The pixels show the information sent to the panel. Actual
brightness, contrast and panel wear depend on the display.

[Readings](#readings) · [Modes](#mode-selection) · [Filter and alerts](#filter-and-alerts) · [Updates](#update-progress) · [Other models](#original-screens-on-the-other-models) · [Pairing](#pairing) · [Animated gestures](#animated-gestures)

## Readings

The examples use 22 °C, 45% relative humidity and a connected Wi-Fi link.
Xiaomi pads the PM2.5 value to three digits. The Rust UI labels the
measurement, spells out the mode and adds a segmented air-quality scale.

| Xiaomi v17 | Rust UI | What to look for |
| :---: | :---: | --- |
| <img src="images/3h/xiaomi/boot.png" alt="Xiaomi Startup" width="256"> | <img src="../sim/golden/ui/boot.png" alt="Rust Startup" width="256"> | **Startup**<br>Xiaomi shows the Mi mark. The Rust application shows the purifier symbol and name. |
| <img src="images/3h/xiaomi/auto-12.png" alt="Xiaomi Auto · 12 µg/m³" width="256"> | <img src="../sim/golden/ui/main_pm12.png" alt="Rust Auto · 12 µg/m³" width="256"> | **Auto · 12 µg/m³**<br>Read the PM2.5 value in the center. Temperature and humidity move to the lower corners. |
| <img src="images/3h/xiaomi/auto-60.png" alt="Xiaomi Auto · 60 µg/m³" width="256"> | <img src="../sim/golden/ui/main_pm60.png" alt="Rust Auto · 60 µg/m³" width="256"> | **Auto · 60 µg/m³**<br>The filled portion of the scale increases as the reading rises. |
| <img src="images/3h/xiaomi/auto-130.png" alt="Xiaomi Auto · 130 µg/m³" width="256"> | <img src="../sim/golden/ui/main_pm130.png" alt="Rust Auto · 130 µg/m³" width="256"> | **Auto · 130 µg/m³**<br>The bar and the number use the same particle reading. |
| <img src="images/3h/xiaomi/auto-300.png" alt="Xiaomi Auto · 300 µg/m³" width="256"> | <img src="../sim/golden/ui/main_pm300.png" alt="Rust Auto · 300 µg/m³" width="256"> | **Auto · 300 µg/m³**<br>The scale can fill completely while the number remains readable. |
| <img src="images/3h/xiaomi/fahrenheit.png" alt="Xiaomi Fahrenheit" width="256"> | <img src="../sim/golden/ui/main_fahrenheit.png" alt="Rust Fahrenheit" width="256"> | **Fahrenheit**<br>At 22 °C, the rounded value is 72 °F. The temperature unit changes independently of the particle reading. |
| <img src="images/3h/xiaomi/sleep-8.png" alt="Xiaomi Sleep" width="256"> | <img src="../sim/golden/ui/main_sleep.png" alt="Rust Sleep" width="256"> | **Sleep**<br>PM2.5 is 8 µg/m³. The crescent in the stock status row becomes a text label. |
| <img src="images/3h/xiaomi/favorite-12.png" alt="Xiaomi Favorite" width="256"> | <img src="../sim/golden/ui/main_favorite.png" alt="Rust Favorite" width="256"> | **Favorite**<br>Xiaomi uses one heart for all 15 levels. The Rust screen also shows the selected level, here 9. |
| <img src="images/3h/xiaomi/manual1-12.png" alt="Xiaomi Manual · level 1" width="256"> | <img src="images/3h/level-1.png" alt="Rust Manual · level 1" width="256"> | **Manual · level 1**<br>The wave count and the Level 1 label identify the same setting. |
| <img src="images/3h/xiaomi/level2-12.png" alt="Xiaomi Manual · level 2" width="256"> | <img src="../sim/golden/ui/main_level2.png" alt="Rust Manual · level 2" width="256"> | **Manual · level 2**<br>The wave count and the Level 2 label identify the same setting. |
| <img src="images/3h/xiaomi/manual3-12.png" alt="Xiaomi Manual · level 3" width="256"> | <img src="images/3h/level-3.png" alt="Rust Manual · level 3" width="256"> | **Manual · level 3**<br>The wave count and the Level 3 label identify the same setting. |
| <img src="images/3h/xiaomi/network-unprovisioned.png" alt="Xiaomi main screen without a Wi-Fi connection" width="256"> | <img src="../sim/golden/ui/net_unprovisioned.png" alt="Rust unprovisioned Wi-Fi indicator" width="256"> | **Wi-Fi unprovisioned**<br>The original screen leaves the Wi-Fi position empty. The Rust UI hides the icon too. |

## Mode selection

After a short press the original UI briefly enlarges the selected icon.
The Rust list highlights the selection and shows where the next press
will take you. Smartmi has no Manual levels and uses a shorter list.

| Xiaomi v17 | Rust UI | What to look for |
| :---: | :---: | --- |
| <img src="images/3h/xiaomi/mode-auto.png" alt="Xiaomi Auto" width="256"> | <img src="../sim/golden/ui/mode_auto.png" alt="Rust Auto" width="256"> | **Auto**<br>Automatic speed control. |
| <img src="images/3h/xiaomi/mode-sleep.png" alt="Xiaomi Sleep" width="256"> | <img src="../sim/golden/ui/mode_sleep.png" alt="Rust Sleep" width="256"> | **Sleep**<br>Quiet operation. |
| <img src="images/3h/xiaomi/mode-favorite.png" alt="Xiaomi Favorite" width="256"> | <img src="../sim/golden/ui/mode_favorite.png" alt="Rust Favorite" width="256"> | **Favorite**<br>Return to the saved Favorite speed. |
| <img src="images/3h/xiaomi/mode-manual1.png" alt="Xiaomi Level 1" width="256"> | <img src="images/3h/select-level-1.png" alt="Rust Level 1" width="256"> | **Level 1**<br>First Manual speed after Sleep. |
| <img src="images/3h/xiaomi/mode-manual2.png" alt="Xiaomi Level 2" width="256"> | <img src="images/3h/select-level-2.png" alt="Rust Level 2" width="256"> | **Level 2**<br>Middle Manual speed. |
| <img src="images/3h/xiaomi/mode-manual3.png" alt="Xiaomi Level 3" width="256"> | <img src="images/3h/select-level-3.png" alt="Rust Level 3" width="256"> | **Level 3**<br>Last Manual speed before Favorite. |

## Filter and alerts

The filter-life examples use the same percentage on both renderers.
An unread tag is a separate condition from zero remaining life.

| Xiaomi v17 | Rust UI | What to look for |
| :---: | :---: | --- |
| <img src="images/3h/xiaomi/filter100.png" alt="Xiaomi Filter · 100%" width="256"> | <img src="../sim/golden/ui/filter_life.png" alt="Rust Filter · 100%" width="256"> | **Filter · 100%**<br>Full remaining life. |
| <img src="images/3h/xiaomi/filter7.png" alt="Xiaomi Filter · 7%" width="256"> | <img src="images/3h/filter-7.png" alt="Rust Filter · 7%" width="256"> | **Filter · 7%**<br>A low remaining value is still a valid reading. |
| <img src="images/3h/xiaomi/filter0.png" alt="Xiaomi Filter · 0%" width="256"> | <img src="images/3h/filter-0.png" alt="Rust Filter · 0%" width="256"> | **Filter · 0%**<br>The calculated lifetime has been exhausted. |
| <img src="images/3h/xiaomi/filter-warning.png" alt="Xiaomi Filter recognition" width="256"> | <img src="../sim/golden/ui/filter_unknown.png" alt="Rust Filter recognition" width="256"> | **Filter recognition**<br>These warnings differ. Xiaomi requests an official filter. The Rust UI reports a tag read failure, explains the fallback and suggests reinserting the filter. |
| <img src="images/3h/xiaomi/door.png" alt="Xiaomi Open filter door" width="256"> | <img src="../sim/golden/ui/door.png" alt="Rust Open filter door" width="256"> | **Open filter door**<br>The Rust screen also explains how to resume operation and how to start a filter reset. |
| <img src="images/3h/xiaomi/motor-error.png" alt="Xiaomi Motor error" width="256"> | <img src="../sim/golden/ui/fault.png" alt="Rust Motor error" width="256"> | **Motor error**<br>The Rust UI shows fault 1 and the local fan restart gesture. A restart needs confirmation. |
| <img src="images/3h/xiaomi/lock.png" alt="Xiaomi Child lock" width="256"> | <img src="../sim/golden/ui/note_child_lock.png" alt="Rust Child lock" width="256"> | **Child lock**<br>The stock confirmation uses a closed padlock. The Rust notice shown on a blocked touch also explains the unlock gesture. |

## Update progress

The Wi-Fi processor can include an integer percentage in
`down MIIO_net_change updating <percent>`. The [progress tracker](../mcu/crates/miio-device/src/progress.rs)
retains the highest value reported in the session. It never advances the
bar just because time has passed.

| Xiaomi v17 | Rust UI | What to look for |
| :---: | :---: | --- |
| <img src="images/3h/xiaomi/update.png" alt="Xiaomi No percentage" width="256"> | <img src="../sim/golden/ui/update_unknown.png" alt="Rust No percentage" width="256"> | **No percentage**<br>The original status and an MCU update request have no measured completion percentage. The Rust bar stays empty. |
| <img src="images/3h/xiaomi/update.png" alt="Xiaomi ESP32 update at 42%" width="256"> | <img src="../sim/golden/ui/update.png" alt="Rust ESP32 update at 42%" width="256"> | **ESP32 update at 42%**<br>With progress reports, all five profiles can show a percentage. Xiaomi v17 has a single update notice. |

The companion reports 0–49 during writing, 50 before restart, 51–99 for
boot checks and 100 once the image is confirmed. These values describe
the ESP32 update. [MCU handoff](UPDATE_ENTRY.md) is a different operation.

## Original screens on the other models

These frames come from Xiaomi firmware 0023 on the 4, 0027 on the 4 Pro and
0057 on the Elite, and from Smartmi firmware 0021, each running in an emulator.
A dash marks a screen that was not captured on that model. Smartmi has no Manual levels, and the 4
shows no second reading.

| Screen | 4 | 4 Pro | Elite | Smartmi |
| --- | :---: | :---: | :---: | :---: |
| **Startup** | <img src="images/4/xiaomi/startup.png" alt="4 · Startup" width="192"> | <img src="images/4-pro/xiaomi/startup.png" alt="4 Pro · Startup" width="192"> | <img src="images/elite/xiaomi/startup.png" alt="Elite · Startup" width="192"> | <img src="images/smartmi/xiaomi/startup.png" alt="Smartmi · Startup" width="192"> |
| **Filter life at power-on** | <img src="images/4/xiaomi/filter-life.png" alt="4 · Filter life at power-on" width="192"> | <img src="images/4-pro/xiaomi/filter-life.png" alt="4 Pro · Filter life at power-on" width="192"> | <img src="images/elite/xiaomi/filter-life.png" alt="Elite · Filter life at power-on" width="192"> | <img src="images/smartmi/xiaomi/filter-life.png" alt="Smartmi · Filter life at power-on" width="192"> |
| **Auto** | <img src="images/4/xiaomi/auto.png" alt="4 · Auto" width="192"> | <img src="images/4-pro/xiaomi/auto.png" alt="4 Pro · Auto" width="192"> | <img src="images/elite/xiaomi/auto.png" alt="Elite · Auto" width="192"> | <img src="images/smartmi/xiaomi/auto.png" alt="Smartmi · Auto" width="192"> |
| **Sleep** | <img src="images/4/xiaomi/sleep.png" alt="4 · Sleep" width="192"> | <img src="images/4-pro/xiaomi/sleep.png" alt="4 Pro · Sleep" width="192"> | <img src="images/elite/xiaomi/sleep.png" alt="Elite · Sleep" width="192"> | <img src="images/smartmi/xiaomi/sleep.png" alt="Smartmi · Sleep" width="192"> |
| **Favorite** | <img src="images/4/xiaomi/favorite.png" alt="4 · Favorite" width="192"> | <img src="images/4-pro/xiaomi/favorite.png" alt="4 Pro · Favorite" width="192"> | <img src="images/elite/xiaomi/favorite.png" alt="Elite · Favorite" width="192"> | <img src="images/smartmi/xiaomi/favorite.png" alt="Smartmi · Favorite" width="192"> |
| **Manual · level 3** | <img src="images/4/xiaomi/level-3.png" alt="4 · Manual · level 3" width="192"> | <img src="images/4-pro/xiaomi/level-3.png" alt="4 Pro · Manual · level 3" width="192"> | <img src="images/elite/xiaomi/level-3.png" alt="Elite · Manual · level 3" width="192"> | — |
| **More coarse particles, or TVOC on Smartmi** | — | <img src="images/4-pro/xiaomi/second-reading.png" alt="4 Pro · More coarse particles, or TVOC on Smartmi" width="192"> | <img src="images/elite/xiaomi/second-reading.png" alt="Elite · More coarse particles, or TVOC on Smartmi" width="192"> | <img src="images/smartmi/xiaomi/second-reading.png" alt="Smartmi · More coarse particles, or TVOC on Smartmi" width="192"> |
| **PM2.5 at 400** | <img src="images/4/xiaomi/high-pm.png" alt="4 · PM2.5 at 400" width="192"> | <img src="images/4-pro/xiaomi/high-pm.png" alt="4 Pro · PM2.5 at 400" width="192"> | <img src="images/elite/xiaomi/high-pm.png" alt="Elite · PM2.5 at 400" width="192"> | <img src="images/smartmi/xiaomi/high-pm.png" alt="Smartmi · PM2.5 at 400" width="192"> |
| **Wi-Fi unprovisioned** | <img src="images/4/xiaomi/network-unprovisioned.png" alt="4 · Wi-Fi unprovisioned" width="192"> | <img src="images/4-pro/xiaomi/network-unprovisioned.png" alt="4 Pro · Wi-Fi unprovisioned" width="192"> | <img src="images/elite/xiaomi/network-unprovisioned.png" alt="Elite · Wi-Fi unprovisioned" width="192"> | <img src="images/smartmi/xiaomi/network-unprovisioned.png" alt="Smartmi · Wi-Fi unprovisioned" width="192"> |
| **Mode selection** | <img src="images/4/xiaomi/mode-favorite.png" alt="4 · Mode selection" width="192"> | <img src="images/4-pro/xiaomi/mode-favorite.png" alt="4 Pro · Mode selection" width="192"> | <img src="images/elite/xiaomi/mode-favorite.png" alt="Elite · Mode selection" width="192"> | <img src="images/smartmi/xiaomi/mode-favorite.png" alt="Smartmi · Mode selection" width="192"> |
| **Child lock** | <img src="images/4/xiaomi/lock.png" alt="4 · Child lock" width="192"> | <img src="images/4-pro/xiaomi/lock.png" alt="4 Pro · Child lock" width="192"> | <img src="images/elite/xiaomi/lock.png" alt="Elite · Child lock" width="192"> | <img src="images/smartmi/xiaomi/lock.png" alt="Smartmi · Child lock" width="192"> |
| **Open cover** | — | — | <img src="images/elite/xiaomi/cover-open.png" alt="Elite · Open cover" width="192"> | — |
| **Fan fault** | <img src="images/4/xiaomi/fan-fault.png" alt="4 · Fan fault" width="192"> | <img src="images/4-pro/xiaomi/fan-fault.png" alt="4 Pro · Fan fault" width="192"> | <img src="images/elite/xiaomi/fan-fault.png" alt="Elite · Fan fault" width="192"> | <img src="images/smartmi/xiaomi/fan-fault.png" alt="Smartmi · Fan fault" width="192"> |
| **Unrecognized filter** | <img src="images/4/xiaomi/filter-unrecognized.png" alt="4 · Unrecognized filter" width="192"> | <img src="images/4-pro/xiaomi/filter-unrecognized.png" alt="4 Pro · Unrecognized filter" width="192"> | <img src="images/elite/xiaomi/filter-unrecognized.png" alt="Elite · Unrecognized filter" width="192"> | <img src="images/smartmi/xiaomi/filter-unrecognized.png" alt="Smartmi · Unrecognized filter" width="192"> |

- **4 Pro and Elite:** the dotted bar shows a coarse-particle index without a unit.
- **Elite:** the icons beside Wi-Fi are plasma and UV.
- **Smartmi:** the PM2.5 label pulses when the reading is high.

## Pairing

The next screens use a compatible host and [service 91](MIIO_EXTENSIONS.md#applicability).
The QR encodes the literal text **`0000 0000 000`**. The manual code uses
the same eleven zeros. Neither can pair a device.

| Rust display | When it appears |
| :---: | --- |
| <img src="images/3h/pairing.png" alt="Pairing QR" width="256"> | **Pairing QR**<br>The QR and manual digits share the first page. The remaining pairing time is below the digits. |
| <img src="images/3h/manual.png" alt="Large manual code" width="256"> | **Large manual code**<br>Tap the 3H touch key to switch pages. The large type wraps the eleven zeros into three lines. |
| <img src="../sim/golden/ui/main_window.png" alt="Pairing window" width="256"> | **Pairing window**<br>The Matter symbol and timer appear on the main screen when the host opens a window without sending a code. |
| <img src="../sim/golden/ui/main_window_lock_bare.png" alt="Window with unavailable measurements" width="256"> | **Window with unavailable measurements**<br>The countdown, lock and PM2.5 reading remain visible when the climate readings are missing. |
| <img src="../sim/golden/ui/note_no_slot.png" alt="No free controller slot" width="256"> | **No free controller slot**<br>The host cannot open another pairing slot. |

## Animated gestures

These loops replay the [3H input state machine](../mcu/crates/ui-3h/src/input.rs)
at 100 ms intervals. For single-button holds the animation begins when the
ring appears, one second after pressing. The other boards have
[their own controls](PANEL_INPUT.md).

| Rust display | Gesture and outcome |
| :---: | --- |
| <img src="images/3h/factory-reset.gif" alt="Pairing and factory reset" width="256"> | **Pairing and factory reset**<br>Hold both keys with a compatible Matter host. At five seconds the ring changes to a ten-second countdown. Releasing during that countdown requests pairing. Holding for the full 15 seconds requests a factory reset automatically. |
| <img src="images/3h/network-reset.gif" alt="Network reset" width="256"> | **Network reset**<br>With a plain MIIO host the first five seconds show network reset. Release after the five-second threshold and before the factory reset threshold. |
| <img src="images/3h/power.gif" alt="Power" width="256"> | **Power**<br>Hold the front touch key for three seconds and release to change power. The example starts with the purifier on. |
| <img src="images/3h/sound.gif" alt="Sound" width="256"> | **Sound**<br>Hold the rear button for at least three seconds and release before six to toggle sound. |
| <img src="images/3h/matter-code.gif" alt="Request a Matter code" width="256"> | **Request a Matter code**<br>With the extensions active, continue holding the rear button past the sound step. Release from six seconds until just before ten. At ten seconds the request is cancelled. |
| <img src="images/3h/filter-reset.gif" alt="Reset filter life" width="256"> | **Reset filter life**<br>With the door open, hold the rear button for five seconds and release to request a confirmation. |
| <img src="images/3h/fan-restart.gif" alt="Restart the fan" width="256"> | **Restart the fan**<br>With a motor fault and the door closed, hold the front key for three seconds and release to request a confirmation. |

| Filter reset | Fan restart | Cancelled |
| :---: | :---: | :---: |
| <img src="../sim/golden/ui/confirm_filter.png" alt="Confirm filter reset" width="192"> | <img src="../sim/golden/ui/confirm_restart.png" alt="Confirm fan restart" width="192"> | <img src="../sim/golden/ui/note_cancelled.png" alt="Cancelled" width="192"> |

Tap the front key within five seconds to confirm. The rear key cancels.
These examples only render the UI. The generator discards all actions.

## Other display states

| Waiting for data | Child lock | Below freezing |
| :---: | :---: | :---: |
| <img src="../sim/golden/ui/main_no_reading.png" alt="Waiting for measurements" width="192"> | <img src="../sim/golden/ui/main_lock.png" alt="Lock icon" width="192"> | <img src="../sim/golden/ui/main_cold.png" alt="Negative temperature" width="192"> |

| Bright | Dim | Display off |
| :---: | :---: | :---: |
| <img src="../sim/golden/ui/brightness_bright.png" alt="Brightness bright" width="192"> | <img src="../sim/golden/ui/brightness_dim.png" alt="Brightness dim" width="192"> | <img src="../sim/golden/ui/brightness_off.png" alt="Brightness off" width="192"> |

The brightness screens are temporary selection notices. Choosing Off
lets the display go dark after the notice.

## How the frames were produced

- **Xiaomi 3H** uses the original v17 drawing routines running under
  Unicorn with synthetic inputs. Each displayed window is captured from
  the simulated SPI display path. The startup sequence also matches an
  independent simulator capture. The examples are screen output for comparison.
  The repository contains no manufacturer firmware or extracted font files.
- **Rust** uses the [reference frames](../sim/golden/ui/) rendered
  by the [UI tests](../mcu/crates/ui-3h/tests/golden.rs) and additional
  frames produced by the [gallery example](../mcu/crates/ui-3h/examples/gallery.rs).
  These are deterministic renders, including the zero-only pairing fixture.
  The [simulated display suite](../sim/cortexsim/tests/display.rs) separately
  checks frames transmitted by the running firmware.
- To regenerate the additional Rust images and GIFs, install ImageMagick 7
  and run the following from the repository root. The command leaves the
  Xiaomi captures and firmware test fixtures alone.

```sh
cd mcu
cargo run --locked -p ui-3h --example gallery -- ../docs/images/3h
```
