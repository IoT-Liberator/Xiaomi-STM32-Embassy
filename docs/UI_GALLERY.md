# OLED gallery

[Board comparison](PURIFIER_PROFILES.md) · [Display driver](DRIVER_OLED.md) · [How to use the buttons](PANEL_INPUT.md) · [Rendering details](UI_OLED.md)

The gallery shows **128 × 96 pixel display frames**. Rust UI images are reference
frames rendered from the current firmware code with controlled inputs. OEM
columns contain historical emulator captures of the original controller firmware.
Physical validation is recorded in [Runs on real units](UNITS.md).

The shared 11 px Inter Regular labels use Normal autohinting. Other sizes
retain Light hinting. Both preserve the panel's 16 gray levels. Open the
source PNG at native resolution to inspect individual pixels.

A dash means that the model has no such screen or that it was not captured.

[Readings](#readings) · [Cooperative Auto](#cooperative-auto-and-source-inspection) · [Modes](#mode-selection) · [Filter and alerts](#filter-and-alerts) · [Updates](#update-progress) · [Pairing](#pairing) · [Animated gestures](#animated-gestures)

## Readings

### Cooperative Auto and source inspection

The [external air contract](EXTERNAL_AIR.md) lets a host supply independent
observations. These frames use synthetic readings on the five OLED profiles.
They show the MCU renderer without requiring a Matter fabric or a physical panel.

The 3H measures 12 µg/m³ locally. ALPSTUGA supplies the largest fresh PM2.5
value, 34 µg/m³. The 4 Pro supplies a coherent pair of 20 µg/m³ PM2.5 and
80 µg/m³ PM10. Its index of `(80 − 20) × 13 / 20 = 39` sets the speed floor.
That is why **34** appears above **4 Pro**. The Matter mark indicates that an
external source determines Auto demand.

| 4 Pro determines demand | Local climate returns after 3 s | 4 Pro expires first |
| :---: | :---: | :---: |
| <img src="../sim/golden/ui/binding_coarse.png" alt="PM2.5 34, COARSE 39 and 4 Pro" width="192"> | <img src="../sim/golden/ui/binding_climate.png" alt="4 Pro still drives Auto, 22 degrees and 45 percent restored" width="192"> | <img src="../sim/golden/ui/binding_alpstuga.png" alt="ALPSTUGA now drives Auto using PM2.5" width="192"> |

| Return to local control | Four-digit reading | Ionizer | Plasma and UV |
| :---: | :---: | :---: | :---: |
| <img src="../sim/golden/ui/binding_local.png" alt="PM2.5 12 and Local" width="192"> | <img src="../sim/golden/ui/binding_four_digits.png" alt="PM2.5 1234 from ALPSTUGA" width="192"> | <img src="../sim/golden/ui/binding_ionizer.png" alt="4 Pro with ionizer and binding" width="192"> | <img src="../sim/golden/ui/binding_plasma_uv.png" alt="Elite with plasma, UV and binding" width="192"> |

Each change of the source driving Auto replaces the climate line for 3 s,
including a 160 ms fade at each end. A new value from the same source leaves
the timer alone. The name fits between the left margin and Wi-Fi, with an
ellipsis for overflow, a question mark for unsupported glyphs and `Sensor`
for a missing name. Two devices can share a name and remain distinct.
The [renderer tests](../mcu/crates/ui/tests/sources.rs) use a logical clock.
Physical timing depends on panel refresh.

PM1 and standalone PM10 remain available for inspection. A same-source
PM10 and PM2.5 pair can set the coarse floor during overlapping validity.
When gas determines the request, the four TVOC segments show quarters of
the admitted speed relative to its ceiling. The large digits keep PM2.5.
Outside this control view, the local gas index keeps its original scale.

A host request on `91:59` can start a single pass in Auto on an awake, unlocked
OLED. Comparison pages follow the order below and skip pollutants without
readings at the start. Each page lasts 3 s and shows up to three sources,
local first and then in registration slot order. A bright line marks the
maximum across all pages for that pollutant. Dashes indicate missing or
expired values. The last three examples use a synthetic six-channel monitor
in place of the 4 Pro. A local gas index cannot enter a comparison in ppb.

| PM2.5 | TVOC | PM10 | PM1 |
| :---: | :---: | :---: | :---: |
| <img src="../sim/golden/ui/binding_compare_pm25.png" alt="PM2.5 maximum from ALPSTUGA" width="192"> | <img src="../sim/golden/ui/binding_compare_tvoc.png" alt="TVOC in ppb" width="192"> | <img src="../sim/golden/ui/binding_compare_pm10.png" alt="PM10 from the test monitor" width="192"> | <img src="../sim/golden/ui/binding_compare_pm1.png" alt="PM1 from the test monitor" width="192"> |

The three source detail frames below are shown at native width. Compare
the strokes of `PM2.5`, `Temp` and `RH` with the larger numeric readings.
Details advance every 3 s or show one selected source for 5 s. The age in
the header belongs to the oldest valid reading shown. A normal button
action immediately ends the presentation and still performs its usual
function. Pairing, countdowns, prompts, faults, alerts and updates take
priority. The [3C and 4 Lite](PURIFIER_PROFILES.md#segment-display-controllers)
can use three external sources for Auto. Their digits keep showing local
readings and they reject source pages at `91:59`.

| ALPSTUGA | 4 Pro | Six-channel example |
| :---: | :---: | :---: |
| <img src="../sim/golden/ui/binding_details_alpstuga.png" alt="ALPSTUGA with PM2.5, temperature and relative humidity" width="128"> | <img src="../sim/golden/ui/binding_details_four_pro.png" alt="4 Pro with three particulate readings" width="128"> | <img src="../sim/golden/ui/binding_six_channels.png" alt="Test monitor with all six channels" width="128"> |

[Page selection](../mcu/crates/ui/src/panel/sources.rs) · [Drawing](../mcu/crates/ui/src/screens/sources.rs) · [Example inputs](../mcu/crates/ui/tests/binding/gallery.rs) · [CortexSim display tests](../sim/cortexsim/tests/particles/source_display.rs)

### H44 on all five OLED profiles

Each frame shows Auto mode, 20 µg/m³ PM2.5, 22 °C and 45% relative humidity.
The two H44 cases hold the words at byte offsets 8 and 10 at 80 and 8. Selector 1
decodes the index as `(80 − 20) × 13 / 20 = 39`, lighting three `COARSE` segments.
Selector 0 uses the direct index 8, which lights one segment on the `COARSE`
bar. If gas controls Auto, the `TVOC` demand bar takes its place. The large
digits continue to show PM2.5. [H44 layout](DRIVER_PMS.md#h44-secondary-channel) · [Auto speed](AUTO_CURVE.md)

| OLED profile | Selector 1 · Index 39 | Selector 0 · Index 8 |
| --- | :---: | :---: |
| **3H (MB3)** | <img src="../sim/golden/ui/bar_coarse_39.png" alt="3H: PM2.5 20, COARSE, three lit segments" width="192"> | <img src="../sim/golden/ui/bar_coarse_8.png" alt="3H: PM2.5 20, COARSE, one lit segment" width="192"> |
| **4 (MB5)** · ionizer on | <img src="../sim/golden/ui/bar_coarse_39_ionizer.png" alt="4: ionizer icon, PM2.5 20, COARSE, three lit segments" width="192"> | <img src="../sim/golden/ui/bar_coarse_8_ionizer.png" alt="4: ionizer icon, PM2.5 20, COARSE, one lit segment" width="192"> |
| **4 Pro (VB4)** · ionizer on | <img src="../sim/golden/ui/bar_coarse_39_ionizer.png" alt="4 Pro: ionizer icon, PM2.5 20, COARSE, three lit segments" width="192"> | <img src="../sim/golden/ui/bar_coarse_8_ionizer.png" alt="4 Pro: ionizer icon, PM2.5 20, COARSE, one lit segment" width="192"> |
| **Elite (MEB1)** · plasma and UV on | <img src="../sim/golden/ui/bar_coarse_39_plasma_uv.png" alt="Elite: plasma and UV icons, PM2.5 20, COARSE, three lit segments" width="192"> | <img src="../sim/golden/ui/bar_coarse_8_plasma_uv.png" alt="Elite: plasma and UV icons, PM2.5 20, COARSE, one lit segment" width="192"> |
| **Smartmi (ZA1)** · local VOC index rises to 350 | <img src="../sim/golden/ui/bar_coarse_39.png" alt="Smartmi at equal demand, PM2.5 20 and three COARSE segments" width="192"> | <img src="../sim/golden/ui/bar_tvoc_auto_350.png" alt="Smartmi under gas control, PM2.5 20 and four TVOC segments" width="192"> |

The [reference frame tests](../mcu/crates/ui/tests/golden.rs) compare the 4 and
4 Pro frames pixel for pixel. On Smartmi, the first control pass uses a VOC
index of 60. One second later the index reaches 350 and requests 1,728 RPM.
With selector 1, COARSE already requests 1,728 RPM and retains the tie.
With selector 0, COARSE requests 420 RPM and PM2.5 requests 1,025 RPM.
Gas wins and lights all four segments because 1,728 RPM exceeds three
quarters of the 2,150 RPM ceiling. These are requests before the motor ramp.

Matter's PM10 remains numeric. For both selectors the ESP32 companion reads
the value 80 from `91:11`, while `91:15` carries the unitless index. The H44
PM10 mass interpretation remains provisional. [Companion particle readings](MIIO_EXTENSIONS.md#particle-readings)

### Other sensor inputs

These frames keep the same PM2.5 and climate readings. Bar selection follows
the available sensor channels. [Bar priority and thresholds](UI_OLED.md#main-screen)

| OLED profile and sensor input | Rust UI | Bar |
| --- | :---: | --- |
| **4** · H42, PM10 80 µg/m³ | <img src="../sim/golden/ui/bar_pm10_80_ionizer.png" alt="4: PM2.5 20, PM10 bar with three lit segments" width="192"> | `PM10` · three segments |
| **3H** · H43 | <img src="../sim/golden/ui/bar_pm25_20.png" alt="3H: PM2.5 20, fine-particle bar with one lit segment" width="192"> | PM2.5 · one segment |
| **Smartmi** · VOC index 350, no H44 index, gas response enabled | <img src="../sim/golden/ui/bar_tvoc_auto_350.png" alt="Smartmi showing PM2.5 20 and four TVOC demand segments" width="192"> | `TVOC` · four segments on the demand scale |
| **Smartmi** · same readings, [particle-only filter](EXTERNAL_AIR.md#encoding) selected with `91:57` body `02 00` | <img src="../sim/golden/ui/bar_tvoc_350.png" alt="Smartmi showing PM2.5 20 and three TVOC index segments" width="192"> | `TVOC` · three segments on the local index scale |

### Historical OEM comparison

The original firmware pads the PM2.5 value to three digits. The Rust UI
uses the natural digit count and labels the particle reading. The last column
shows reference scenes from the shared renderer for comparison.

| Screen | 3H OEM (v17) | 4 OEM (v23) | 4 Pro OEM (v27) | Elite OEM (v57) | ZA1 OEM (v21) | Rust UI |
| --- | :---: | :---: | :---: | :---: | :---: | :---: |
| **Startup** | <img src="images/3h/xiaomi/boot.png" alt="3H: Startup" width="128"> | <img src="images/4/xiaomi/boot.png" alt="4: Startup" width="128"> | <img src="images/4-pro/xiaomi/boot.png" alt="4 Pro: Startup" width="128"> | <img src="images/elite/xiaomi/boot.png" alt="Elite: Startup" width="128"> | <img src="images/smartmi/xiaomi/boot.png" alt="ZA1: Startup" width="128"> | <img src="../sim/golden/ui/boot.png" alt="Rust UI: Startup" width="128"> |
| **Auto · 12 µg/m³** | <img src="images/3h/xiaomi/auto-12.png" alt="3H: Auto · 12 µg/m³" width="128"> | <img src="images/4/xiaomi/auto-12.png" alt="4: Auto · 12 µg/m³" width="128"> | <img src="images/4-pro/xiaomi/auto-12.png" alt="4 Pro: Auto · 12 µg/m³" width="128"> | <img src="images/elite/xiaomi/auto-12.png" alt="Elite: Auto · 12 µg/m³" width="128"> | <img src="images/smartmi/xiaomi/auto-12.png" alt="ZA1: Auto · 12 µg/m³" width="128"> | <img src="../sim/golden/ui/main_pm12.png" alt="Rust UI: Auto · 12 µg/m³" width="128"> |
| **Auto · 60 µg/m³** | <img src="images/3h/xiaomi/auto-60.png" alt="3H: Auto · 60 µg/m³" width="128"> | <img src="images/4/xiaomi/auto-60.png" alt="4: Auto · 60 µg/m³" width="128"> | <img src="images/4-pro/xiaomi/auto-60.png" alt="4 Pro: Auto · 60 µg/m³" width="128"> | <img src="images/elite/xiaomi/auto-60.png" alt="Elite: Auto · 60 µg/m³" width="128"> | <img src="images/smartmi/xiaomi/auto-60.png" alt="ZA1: Auto · 60 µg/m³" width="128"> | <img src="../sim/golden/ui/main_pm60.png" alt="Rust UI: Auto · 60 µg/m³" width="128"> |
| **Auto · 130 µg/m³** | <img src="images/3h/xiaomi/auto-130.png" alt="3H: Auto · 130 µg/m³" width="128"> | <img src="images/4/xiaomi/auto-130.png" alt="4: Auto · 130 µg/m³" width="128"> | <img src="images/4-pro/xiaomi/auto-130.png" alt="4 Pro: Auto · 130 µg/m³" width="128"> | <img src="images/elite/xiaomi/auto-130.png" alt="Elite: Auto · 130 µg/m³" width="128"> | <img src="images/smartmi/xiaomi/auto-130.png" alt="ZA1: Auto · 130 µg/m³" width="128"> | <img src="../sim/golden/ui/main_pm130.png" alt="Rust UI: Auto · 130 µg/m³" width="128"> |
| **Auto · 300 µg/m³** | <img src="images/3h/xiaomi/auto-300.png" alt="3H: Auto · 300 µg/m³" width="128"> | <img src="images/4/xiaomi/auto-300.png" alt="4: Auto · 300 µg/m³" width="128"> | <img src="images/4-pro/xiaomi/auto-300.png" alt="4 Pro: Auto · 300 µg/m³" width="128"> | <img src="images/elite/xiaomi/auto-300.png" alt="Elite: Auto · 300 µg/m³" width="128"> | <img src="images/smartmi/xiaomi/auto-300.png" alt="ZA1: Auto · 300 µg/m³" width="128"> | <img src="../sim/golden/ui/main_pm300.png" alt="Rust UI: Auto · 300 µg/m³" width="128"> |
| **Fahrenheit** | <img src="images/3h/xiaomi/fahrenheit.png" alt="3H: Fahrenheit" width="128"> | <img src="images/4/xiaomi/fahrenheit.png" alt="4: Fahrenheit" width="128"> | <img src="images/4-pro/xiaomi/fahrenheit.png" alt="4 Pro: Fahrenheit" width="128"> | — | — | <img src="../sim/golden/ui/main_fahrenheit.png" alt="Rust UI: Fahrenheit" width="128"> |
| **Sleep · 8 µg/m³** | <img src="images/3h/xiaomi/sleep-8.png" alt="3H: Sleep · 8 µg/m³" width="128"> | <img src="images/4/xiaomi/sleep-8.png" alt="4: Sleep · 8 µg/m³" width="128"> | <img src="images/4-pro/xiaomi/sleep-8.png" alt="4 Pro: Sleep · 8 µg/m³" width="128"> | <img src="images/elite/xiaomi/sleep-8.png" alt="Elite: Sleep · 8 µg/m³" width="128"> | <img src="images/smartmi/xiaomi/sleep-8.png" alt="ZA1: Sleep · 8 µg/m³" width="128"> | <img src="../sim/golden/ui/main_sleep.png" alt="Rust UI: Sleep · 8 µg/m³" width="128"> |
| **Favorite** | <img src="images/3h/xiaomi/favorite-12.png" alt="3H: Favorite" width="128"> | <img src="images/4/xiaomi/favorite-12.png" alt="4: Favorite" width="128"> | <img src="images/4-pro/xiaomi/favorite-12.png" alt="4 Pro: Favorite" width="128"> | <img src="images/elite/xiaomi/favorite-12.png" alt="Elite: Favorite" width="128"> | <img src="images/smartmi/xiaomi/favorite-12.png" alt="ZA1: Favorite" width="128"> | <img src="../sim/golden/ui/main_favorite.png" alt="Rust UI: Favorite" width="128"> |
| **Manual · level 1** | <img src="images/3h/xiaomi/manual1-12.png" alt="3H: Manual · level 1" width="128"> | <img src="images/4/xiaomi/manual1-12.png" alt="4: Manual · level 1" width="128"> | <img src="images/4-pro/xiaomi/manual1-12.png" alt="4 Pro: Manual · level 1" width="128"> | <img src="images/elite/xiaomi/manual1-12.png" alt="Elite: Manual · level 1" width="128"> | — | <img src="../sim/golden/ui/main_level1.png" alt="Rust UI: Manual · level 1" width="128"> |
| **Manual · level 2** | <img src="images/3h/xiaomi/level2-12.png" alt="3H: Manual · level 2" width="128"> | <img src="images/4/xiaomi/level2-12.png" alt="4: Manual · level 2" width="128"> | <img src="images/4-pro/xiaomi/level2-12.png" alt="4 Pro: Manual · level 2" width="128"> | <img src="images/elite/xiaomi/level2-12.png" alt="Elite: Manual · level 2" width="128"> | — | <img src="../sim/golden/ui/main_level2.png" alt="Rust UI: Manual · level 2" width="128"> |
| **Manual · level 3** | <img src="images/3h/xiaomi/manual3-12.png" alt="3H: Manual · level 3" width="128"> | <img src="images/4/xiaomi/manual3-12.png" alt="4: Manual · level 3" width="128"> | <img src="images/4-pro/xiaomi/manual3-12.png" alt="4 Pro: Manual · level 3" width="128"> | <img src="images/elite/xiaomi/manual3-12.png" alt="Elite: Manual · level 3" width="128"> | — | <img src="../sim/golden/ui/main_level3.png" alt="Rust UI: Manual · level 3" width="128"> |
| **OEM secondary reading** | — | — | <img src="images/4-pro/xiaomi/second-reading.png" alt="4 Pro OEM: PM10" width="128"> | <img src="images/elite/xiaomi/second-reading.png" alt="Elite OEM: PM10" width="128"> | <img src="images/smartmi/xiaomi/second-reading.png" alt="ZA1 OEM: TVOC" width="128"> | [Other sensor inputs](#other-sensor-inputs) |
| **Wi-Fi unprovisioned** | <img src="images/3h/xiaomi/network-unprovisioned.png" alt="3H: Wi-Fi unprovisioned" width="128"> | <img src="images/4/xiaomi/network-unprovisioned.png" alt="4: Wi-Fi unprovisioned" width="128"> | <img src="images/4-pro/xiaomi/network-unprovisioned.png" alt="4 Pro: Wi-Fi unprovisioned" width="128"> | <img src="images/elite/xiaomi/network-unprovisioned.png" alt="Elite: Wi-Fi unprovisioned" width="128"> | <img src="images/smartmi/xiaomi/network-unprovisioned.png" alt="ZA1: Wi-Fi unprovisioned" width="128"> | <img src="../sim/golden/ui/net_unprovisioned.png" alt="Rust UI: Wi-Fi unprovisioned" width="128"> |

- The OEM secondary reading examples have 6 µg/m³ PM2.5 and 48% humidity.
- **Function icons:** beside the PM2.5 label, while the ionizer, plasma, UV or
  child lock is on.
- **Fahrenheit:** the unit changes independently of the particle reading. The
  Rust UI rounds 22 °C to 72 °F.
- **Favorite:** one heart stands for every level.
- **ZA1** has no Manual levels. Its PM2.5 label pulses at high readings.
- **Wi-Fi unprovisioned:** the 3H, Elite and ZA1 hide the icon. The 4, 4 Pro and
  the Rust UI show it with an exclamation mark.

## Mode selection

After a short press the symbol of the new mode is shown large. The Rust UI adds
its name. ZA1 has no Manual levels and uses a shorter list.

| Screen | 3H OEM (v17) | 4 OEM (v23) | 4 Pro OEM (v27) | Elite OEM (v57) | ZA1 OEM (v21) | Rust UI |
| --- | :---: | :---: | :---: | :---: | :---: | :---: |
| **Auto** | <img src="images/3h/xiaomi/mode-auto.png" alt="3H: Auto" width="128"> | <img src="images/4/xiaomi/mode-auto.png" alt="4: Auto" width="128"> | <img src="images/4-pro/xiaomi/mode-auto.png" alt="4 Pro: Auto" width="128"> | <img src="images/elite/xiaomi/mode-auto.png" alt="Elite: Auto" width="128"> | <img src="images/smartmi/xiaomi/mode-auto.png" alt="ZA1: Auto" width="128"> | <img src="../sim/golden/ui/mode_auto.png" alt="Rust UI: Auto" width="128"> |
| **Sleep** | <img src="images/3h/xiaomi/mode-sleep.png" alt="3H: Sleep" width="128"> | <img src="images/4/xiaomi/mode-sleep.png" alt="4: Sleep" width="128"> | <img src="images/4-pro/xiaomi/mode-sleep.png" alt="4 Pro: Sleep" width="128"> | <img src="images/elite/xiaomi/mode-sleep.png" alt="Elite: Sleep" width="128"> | <img src="images/smartmi/xiaomi/mode-sleep.png" alt="ZA1: Sleep" width="128"> | <img src="../sim/golden/ui/mode_sleep.png" alt="Rust UI: Sleep" width="128"> |
| **Favorite** | <img src="images/3h/xiaomi/mode-favorite.png" alt="3H: Favorite" width="128"> | <img src="images/4/xiaomi/mode-favorite.png" alt="4: Favorite" width="128"> | <img src="images/4-pro/xiaomi/mode-favorite.png" alt="4 Pro: Favorite" width="128"> | <img src="images/elite/xiaomi/mode-favorite.png" alt="Elite: Favorite" width="128"> | <img src="images/smartmi/xiaomi/mode-favorite.png" alt="ZA1: Favorite" width="128"> | <img src="../sim/golden/ui/mode_favorite.png" alt="Rust UI: Favorite" width="128"> |
| **Level 1** | <img src="images/3h/xiaomi/mode-manual1.png" alt="3H: Level 1" width="128"> | <img src="images/4/xiaomi/mode-manual1.png" alt="4: Level 1" width="128"> | <img src="images/4-pro/xiaomi/mode-manual1.png" alt="4 Pro: Level 1" width="128"> | <img src="images/elite/xiaomi/mode-manual1.png" alt="Elite: Level 1" width="128"> | — | <img src="../sim/golden/ui/mode_level1.png" alt="Rust UI: Level 1" width="128"> |
| **Level 2** | <img src="images/3h/xiaomi/mode-manual2.png" alt="3H: Level 2" width="128"> | <img src="images/4/xiaomi/mode-manual2.png" alt="4: Level 2" width="128"> | <img src="images/4-pro/xiaomi/mode-manual2.png" alt="4 Pro: Level 2" width="128"> | <img src="images/elite/xiaomi/mode-manual2.png" alt="Elite: Level 2" width="128"> | — | <img src="../sim/golden/ui/mode_level2.png" alt="Rust UI: Level 2" width="128"> |
| **Level 3** | <img src="images/3h/xiaomi/mode-manual3.png" alt="3H: Level 3" width="128"> | <img src="images/4/xiaomi/mode-manual3.png" alt="4: Level 3" width="128"> | <img src="images/4-pro/xiaomi/mode-manual3.png" alt="4 Pro: Level 3" width="128"> | <img src="images/elite/xiaomi/mode-manual3.png" alt="Elite: Level 3" width="128"> | — | <img src="../sim/golden/ui/mode_level3.png" alt="Rust UI: Level 3" width="128"> |
| **Plasma on** | — | — | — | <img src="images/elite/xiaomi/plasma-on.png" alt="Elite: Plasma on" width="128"> | — | <img src="../sim/golden/ui/elite_plasma_on.png" alt="Rust UI: Plasma on" width="128"> |
| **Plasma off** | — | — | — | <img src="images/elite/xiaomi/plasma-off.png" alt="Elite: Plasma off" width="128"> | — | <img src="../sim/golden/ui/elite_plasma_off.png" alt="Rust UI: Plasma off" width="128"> |
| **UV off** | — | — | — | <img src="images/elite/xiaomi/uv-off.png" alt="Elite: UV off" width="128"> | — | <img src="../sim/golden/ui/elite_uv_off.png" alt="Rust UI: UV off" width="128"> |

## Filter and alerts

An unread tag is a separate condition from zero remaining life.

| Screen | 3H OEM (v17) | 4 OEM (v23) | 4 Pro OEM (v27) | Elite OEM (v57) | ZA1 OEM (v21) | Rust UI |
| --- | :---: | :---: | :---: | :---: | :---: | :---: |
| **Filter · 100%** | <img src="images/3h/xiaomi/filter100.png" alt="3H: Filter · 100%" width="128"> | <img src="images/4/xiaomi/filter100.png" alt="4: Filter · 100%" width="128"> | <img src="images/4-pro/xiaomi/filter100.png" alt="4 Pro: Filter · 100%" width="128"> | <img src="images/elite/xiaomi/filter100.png" alt="Elite: Filter · 100%" width="128"> | <img src="images/smartmi/xiaomi/filter100.png" alt="ZA1: Filter · 100%" width="128"> | <img src="../sim/golden/ui/filter_100.png" alt="Rust UI: Filter · 100%" width="128"> |
| **Filter · 7% (ZA1: 4%)** | <img src="images/3h/xiaomi/filter7.png" alt="3H: Filter · 7% (ZA1: 4%)" width="128"> | — | — | — | <img src="images/smartmi/xiaomi/filter-low.png" alt="ZA1: Filter · 7% (ZA1: 4%)" width="128"> | <img src="../sim/golden/ui/filter_7.png" alt="Rust UI: Filter · 7% (ZA1: 4%)" width="128"> |
| **Filter · 0%** | <img src="images/3h/xiaomi/filter0.png" alt="3H: Filter · 0%" width="128"> | — | <img src="images/4-pro/xiaomi/filter0.png" alt="4 Pro: Filter · 0%" width="128"> | — | <img src="images/smartmi/xiaomi/filter0.png" alt="ZA1: Filter · 0%" width="128"> | <img src="../sim/golden/ui/filter_0.png" alt="Rust UI: Filter · 0%" width="128"> |
| **Filter not recognized** | <img src="images/3h/xiaomi/filter-warning.png" alt="3H: Filter not recognized" width="128"> | <img src="images/4/xiaomi/filter-warning.png" alt="4: Filter not recognized" width="128"> | <img src="images/4-pro/xiaomi/filter-warning.png" alt="4 Pro: Filter not recognized" width="128"> | <img src="images/elite/xiaomi/filter-warning.png" alt="Elite: Filter not recognized" width="128"> | <img src="images/smartmi/xiaomi/filter-warning.png" alt="ZA1: Filter not recognized" width="128"> | <img src="../sim/golden/ui/filter_unknown.png" alt="Rust UI: Filter not recognized" width="128"> |
| **Filter door open** | <img src="images/3h/xiaomi/door.png" alt="3H: Filter door open" width="128"> | — | — | — | — | <img src="../sim/golden/ui/3h_door.png" alt="Rust UI: Filter door open" width="128"> |
| **Top cover open** | — | — | — | <img src="images/elite/xiaomi/lid.png" alt="Elite: Top cover open" width="128"> | — | <img src="../sim/golden/ui/elite_cover.png" alt="Rust UI: Top cover open" width="128"> |
| **Motor error** | <img src="images/3h/xiaomi/motor-error.png" alt="3H: Motor error" width="128"> | <img src="images/4/xiaomi/motor-error.png" alt="4: Motor error" width="128"> | <img src="images/4-pro/xiaomi/motor-error.png" alt="4 Pro: Motor error" width="128"> | <img src="images/elite/xiaomi/motor-error.png" alt="Elite: Motor error" width="128"> | <img src="images/smartmi/xiaomi/motor-error.png" alt="ZA1: Motor error" width="128"> | <img src="../sim/golden/ui/3h_fan.png" alt="Rust UI: Motor error" width="128"> |
| **Child lock** | <img src="images/3h/xiaomi/lock.png" alt="3H: Child lock" width="128"> | <img src="images/4/xiaomi/lock.png" alt="4: Child lock" width="128"> | <img src="images/4-pro/xiaomi/lock.png" alt="4 Pro: Child lock" width="128"> | <img src="images/elite/xiaomi/lock.png" alt="Elite: Child lock" width="128"> | <img src="images/smartmi/xiaomi/lock.png" alt="ZA1: Child lock" width="128"> | <img src="../sim/golden/ui/note_child_lock.png" alt="Rust UI: Child lock" width="128"> |
| **Unlocked** | <img src="images/3h/xiaomi/unlock.png" alt="3H: Unlocked" width="128"> | <img src="images/4/xiaomi/unlock.png" alt="4: Unlocked" width="128"> | <img src="images/4-pro/xiaomi/unlock.png" alt="4 Pro: Unlocked" width="128"> | <img src="images/elite/xiaomi/unlock.png" alt="Elite: Unlocked" width="128"> | <img src="images/smartmi/xiaomi/unlock.png" alt="ZA1: Unlocked" width="128"> | <img src="../sim/golden/ui/note_unlocked.png" alt="Rust UI: Unlocked" width="128"> |

- **Alerts carry no text** in the Rust UI. The warning triangle is always in the
  same place.
- **Filter not recognized:** a question mark tells this from a worn filter.
- **Child lock:** the same screen answers a touch that the lock refuses.

### Model-specific alert artwork

A blocked fan, an open door and an open cover are drawn for the unit at hand.

| Rust UI | 3H | 4 | 4 Pro | Elite | ZA1 |
| --- | :---: | :---: | :---: | :---: | :---: |
| **Fan blocked** | <img src="../sim/golden/ui/3h_fan.png" alt="3H: Fan blocked" width="128"> | <img src="../sim/golden/ui/4_fan.png" alt="4: Fan blocked" width="128"> | <img src="../sim/golden/ui/4pro_fan.png" alt="4 Pro: Fan blocked" width="128"> | <img src="../sim/golden/ui/elite_fan.png" alt="Elite: Fan blocked" width="128"> | <img src="../sim/golden/ui/za1_fan.png" alt="ZA1: Fan blocked" width="128"> |
| **Filter door open** | <img src="../sim/golden/ui/3h_door.png" alt="3H: Filter door open" width="128"> | <img src="../sim/golden/ui/4_door.png" alt="4: Filter door open" width="128"> | <img src="../sim/golden/ui/4pro_door.png" alt="4 Pro: Filter door open" width="128"> | — | <img src="../sim/golden/ui/za1_door.png" alt="ZA1: Filter door open" width="128"> |
| **Top cover open** | — | <img src="../sim/golden/ui/4_cover.png" alt="4: Top cover open" width="128"> | <img src="../sim/golden/ui/4pro_cover.png" alt="4 Pro: Top cover open" width="128"> | <img src="../sim/golden/ui/elite_cover.png" alt="Elite: Top cover open" width="128"> | — |

## Update progress

The Wi-Fi processor can include an integer percentage in
`down MIIO_net_change updating <percent>`. The [progress tracker](../mcu/crates/miio-device/src/progress.rs)
retains the highest value reported in the session. It never advances the
bar just because time has passed.

| Screen | 3H OEM (v17) | 4 OEM (v23) | 4 Pro OEM (v27) | Elite OEM (v57) | ZA1 OEM (v21) | Rust UI |
| --- | :---: | :---: | :---: | :---: | :---: | :---: |
| **No percentage** | <img src="images/3h/xiaomi/update.png" alt="3H: No percentage" width="128"> | — | — | — | — | <img src="../sim/golden/ui/update_unknown.png" alt="Rust UI: No percentage" width="128"> |
| **ESP32 update at 42%** | — | — | — | — | — | <img src="../sim/golden/ui/update.png" alt="Rust UI: ESP32 update at 42%" width="128"> |

The original 3H firmware has a single update notice. With progress reports, all
five Rust profiles can show a percentage. A session without a percentage
keeps the progress bar hidden.

The companion reports 0–49 during writing, 50 before restart, 51–99 for
boot checks and 100 once the image is confirmed. These values describe
the ESP32 update. [MCU handoff](UPDATE_ENTRY.md) is a different operation.

## Pairing

The next screens use a compatible host and [service 91](MIIO_EXTENSIONS.md#applicability).
The QR encodes the literal text **`0000-000-0000`**. The manual code uses
the same eleven zeros. Neither can pair a device.

| Rust UI | When it appears |
| :---: | --- |
| <img src="../sim/golden/ui/qr_pairing.png" alt="Pairing QR" width="256"> | **Pairing QR**<br>The QR and manual digits share the first page. The digits are grouped 4-3-4, with the remaining pairing time below. |
| <img src="../sim/golden/ui/qr_code.png" alt="Large manual code" width="256"> | **Large manual code**<br>Tap the 3H touch key to switch pages. The same groups in large type. |
| <img src="../sim/golden/ui/main_window.png" alt="Pairing window" width="256"> | **Pairing window**<br>The Matter mark replaces the Wi-Fi icon and the time left is above the bar when the host opens a window without sending a code. |
| <img src="../sim/golden/ui/main_window_lock_bare.png" alt="Window with unavailable measurements" width="256"> | **Window with unavailable measurements**<br>The countdown, lock and PM2.5 reading remain visible when the climate readings are missing. |
| <img src="../sim/golden/ui/note_no_slot.png" alt="No free controller slot" width="256"> | **No free controller slot**<br>The host cannot open another pairing slot. |
| <img src="../sim/golden/ui/identify.png" alt="Identify" width="256"> | **Identify**<br>Blinks while a controller asks the purifier to show itself. |

## Animated gestures

These loops replay the [3H input state machine](../mcu/crates/ui/src/keys/mod.rs)
at 100 ms intervals. For single-button holds the animation begins when the
ring appears, one second after pressing. The other boards have
[their own controls](PANEL_INPUT.md).

| Rust UI | Gesture and outcome |
| :---: | --- |
| <img src="images/3h/boot.gif" alt="Startup" width="256"> | **Startup**<br>The logo brightens for a second, then its ring turns. |
| <img src="images/3h/factory-reset.gif" alt="Pairing and factory reset" width="256"> | **Pairing and factory reset**<br>Hold both keys with a compatible Matter host. At five seconds the ring changes to a ten-second countdown. Releasing during that countdown requests pairing. Holding for the full 15 seconds requests a factory reset automatically. |
| <img src="images/3h/network-reset.gif" alt="Network reset" width="256"> | **Network reset**<br>With a plain MIIO host the first five seconds show network reset. Release after the five-second threshold and before the factory reset threshold. |
| <img src="images/3h/power.gif" alt="Power" width="256"> | **Power**<br>Hold the front touch key for three seconds and release to change power. The example starts with the purifier on. |
| <img src="images/3h/sound.gif" alt="Sound" width="256"> | **Sound**<br>Hold the rear button for at least three seconds and release before six to toggle sound. |
| <img src="images/3h/matter-code.gif" alt="Request a Matter code" width="256"> | **Request a Matter code**<br>With the extensions active, continue holding the rear button past the sound step. Release from six seconds until just before ten. At ten seconds the request is cancelled. |
| <img src="images/3h/filter-reset.gif" alt="Reset filter life" width="256"> | **Reset filter life**<br>With the door open, hold the rear button for five seconds and release to request a confirmation. |
| <img src="images/3h/fan-restart.gif" alt="Restart the fan" width="256"> | **Restart the fan**<br>With a motor fault and the door closed, hold the front key for three seconds and release to request a confirmation. |

| Filter reset | Fan restart | Cancelled |
| :---: | :---: | :---: |
| <img src="../sim/golden/ui/confirm_filter.png" alt="Confirm filter reset" width="192"> | <img src="../sim/golden/ui/3h_confirm_restart.png" alt="Confirm fan restart" width="192"> | <img src="../sim/golden/ui/note_cancelled.png" alt="Cancelled" width="192"> |

Tap the front key within five seconds to confirm. The rear key cancels.
These examples only render the UI. The generator discards all actions.

## Other display states

| Waiting for data | Child lock | Below freezing |
| :---: | :---: | :---: |
| <img src="../sim/golden/ui/main_no_reading.png" alt="Waiting for measurements" width="192"> | <img src="../sim/golden/ui/main_lock.png" alt="Lock icon" width="192"> | <img src="../sim/golden/ui/main_cold.png" alt="Negative temperature" width="192"> |

| Bright | Dim | Display off |
| :---: | :---: | :---: |
| <img src="../sim/golden/ui/brightness_bright.png" alt="Brightness bright" width="192"> | <img src="../sim/golden/ui/brightness_dim.png" alt="Brightness dim" width="192"> | <img src="../sim/golden/ui/brightness_off.png" alt="Brightness off" width="192"> |

The brightness preview lasts two seconds. Selecting Off then lets the
display go dark.

## How the frames were produced

- **Xiaomi 3H** shows the screens of the original v17 with
  synthetic inputs. These are historical reference frames. Each displayed window is captured from
  the simulated SPI display path. The startup sequence also matches an
  independent simulator capture. The examples are screen output for comparison.
  The repository contains no manufacturer firmware or font files.
- **4, 4 Pro, Elite and ZA1** run their original MCU applications from the
  application vectors in CortexSim with synthetic inputs. The 3H unlock screen comes from
  the same setup.
- **Sensor examples** supply decoded readings at the panel's input and run the
  firmware's bar selection and drawing code. [Reference frame tests](../mcu/crates/ui/tests/golden.rs)
- **CortexSim display tests** run the firmware binary and check its transmitted
  OLED frames. The H44 scenario injects both sensor selectors on every OLED board
  and checks segment count alongside `91:11` and `91:15`. [Simulator display tests](../sim/cortexsim/tests/display.rs)
- **Animated gestures** replay the 3H input state machine through the renderer.
  [Gallery example](../mcu/crates/ui/examples/gallery.rs)
- Regenerate the Rust UI PNGs with `UI_GOLDEN_UPDATE=1 cargo test --locked -p purifier-ui --test golden`
  from `mcu`.
- To regenerate the animations, install ImageMagick 7
  and run the following from the repository root.

```sh
cd mcu
cargo run --locked -p purifier-ui --example gallery -- ../docs/images/3h
```
