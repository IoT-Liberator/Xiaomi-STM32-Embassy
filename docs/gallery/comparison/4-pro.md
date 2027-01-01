# 4 Pro · Original and current displays

[Comparison index](README.md) · [3H](3h.md) · [Elite](elite.md) · [4](4.md) · **4 Pro** · [Smartmi](smartmi.md)

**VB4 · Xiaomi v27** · [Home screen](#home-screen) · [Modes](#modes) · [Warnings](#filter-and-warnings)

The original uses a particle symbol above a vertical bar. The current
layout labels the bar when a secondary channel is available. The
Fahrenheit examples show 71 °F in the capture and 72 °F in the rendering.

## Home screen

| Screen | Xiaomi v27 | Current renderer |
| --- | :---: | :---: |
| Startup | ![4 Pro original Startup](../../images/4-pro/xiaomi/boot.png) | ![4 Pro current Startup](../../../sim/golden/ui/boot.png) |
| Auto · 12 | ![4 Pro original Auto · 12](../../images/4-pro/xiaomi/auto-12.png) | ![4 Pro current Auto · 12](../../../sim/golden/ui/4pro_main.png) |
| Auto · 60 | ![4 Pro original Auto · 60](../../images/4-pro/xiaomi/auto-60.png) | ![4 Pro current Auto · 60](../../../sim/golden/ui/main_pm60.png) |
| Auto · 130 | ![4 Pro original Auto · 130](../../images/4-pro/xiaomi/auto-130.png) | ![4 Pro current Auto · 130](../../../sim/golden/ui/main_pm130.png) |
| Auto · 300 | ![4 Pro original Auto · 300](../../images/4-pro/xiaomi/auto-300.png) | ![4 Pro current Auto · 300](../../../sim/golden/ui/main_pm300.png) |
| Fahrenheit | ![4 Pro original Fahrenheit](../../images/4-pro/xiaomi/fahrenheit.png) | ![4 Pro current Fahrenheit](../../../sim/golden/ui/main_fahrenheit.png) |
| Wi-Fi setup | ![4 Pro original Wi-Fi setup](../../images/4-pro/xiaomi/network-unprovisioned.png) | ![4 Pro current Wi-Fi setup](../../../sim/golden/ui/net_unprovisioned.png) |

The Auto rows use matching PM2.5 values in µg/m³. The first current
Auto scene shows the 4 Pro layout. The higher readings use the shared
fine-particle view. Both Wi-Fi examples flag an unconfigured network.

### Secondary reading

| Screen | Xiaomi v27 | Current renderer |
| --- | :---: | :---: |
| Bar layout | ![4 Pro original Bar layout](../../images/4-pro/xiaomi/second-reading.png) | ![4 Pro current high particle reading with COARSE](../../../sim/golden/ui/4pro_main_high.png) |

The original example shows PM2.5 of 6 and 48% humidity. The current
example uses PM2.5 of 135 to show the COARSE bar. Compare the placement
of the gauge. The two examples use different inputs.
[How the bar is chosen](../walkthrough/sensors.md)

## Modes

The current selection preview includes the mode name. The smaller
symbol stays in the footer while the appliance runs.

| Screen | Xiaomi v27 | Current renderer |
| --- | :---: | :---: |
| Auto | ![4 Pro original Auto](../../images/4-pro/xiaomi/mode-auto.png) | ![4 Pro current Auto](../../../sim/golden/ui/mode_auto.png) |
| Sleep | ![4 Pro original Sleep](../../images/4-pro/xiaomi/mode-sleep.png) | ![4 Pro current Sleep](../../../sim/golden/ui/mode_sleep.png) |
| Favorite | ![4 Pro original Favorite](../../images/4-pro/xiaomi/mode-favorite.png) | ![4 Pro current Favorite](../../../sim/golden/ui/mode_favorite.png) |
| Level 1 | ![4 Pro original Level 1](../../images/4-pro/xiaomi/mode-manual1.png) | ![4 Pro current Level 1](../../../sim/golden/ui/mode_level1.png) |
| Level 2 | ![4 Pro original Level 2](../../images/4-pro/xiaomi/mode-manual2.png) | ![4 Pro current Level 2](../../../sim/golden/ui/mode_level2.png) |
| Level 3 | ![4 Pro original Level 3](../../images/4-pro/xiaomi/mode-manual3.png) | ![4 Pro current Level 3](../../../sim/golden/ui/mode_level3.png) |

### While running

| Screen | Xiaomi v27 | Current renderer |
| --- | :---: | :---: |
| Sleep | ![4 Pro original Sleep](../../images/4-pro/xiaomi/sleep-8.png) | ![4 Pro current Sleep](../../../sim/golden/ui/main_sleep.png) |
| Favorite | ![4 Pro original Favorite](../../images/4-pro/xiaomi/favorite-12.png) | ![4 Pro current Favorite](../../../sim/golden/ui/main_favorite.png) |
| Level 1 | ![4 Pro original Level 1](../../images/4-pro/xiaomi/manual1-12.png) | ![4 Pro current Level 1](../../../sim/golden/ui/main_level1.png) |
| Level 2 | ![4 Pro original Level 2](../../images/4-pro/xiaomi/level2-12.png) | ![4 Pro current Level 2](../../../sim/golden/ui/main_level2.png) |
| Level 3 | ![4 Pro original Level 3](../../images/4-pro/xiaomi/manual3-12.png) | ![4 Pro current Level 3](../../../sim/golden/ui/main_level3.png) |

## Filter and warnings

| Screen | Xiaomi v27 | Current renderer |
| --- | :---: | :---: |
| Full | ![4 Pro original Full](../../images/4-pro/xiaomi/filter100.png) | ![4 Pro current Full](../../../sim/golden/ui/filter_100.png) |
| Empty | ![4 Pro original Empty](../../images/4-pro/xiaomi/filter0.png) | ![4 Pro current Empty](../../../sim/golden/ui/filter_0.png) |
| Filter check | ![4 Pro original Filter check](../../images/4-pro/xiaomi/filter-warning.png) | ![4 Pro current Filter check](../../../sim/golden/ui/filter_unknown.png) |
| Fan fault | ![4 Pro original Fan fault](../../images/4-pro/xiaomi/motor-error.png) | ![4 Pro current Fan fault](../../../sim/golden/ui/4pro_fan.png) |
| Child lock | ![4 Pro original Child lock](../../images/4-pro/xiaomi/lock.png) | ![4 Pro current Child lock](../../../sim/golden/ui/note_child_lock.png) |
| Unlocked | ![4 Pro original Unlocked](../../images/4-pro/xiaomi/unlock.png) | ![4 Pro current Unlocked](../../../sim/golden/ui/note_unlocked.png) |

The current filter warning uses a question mark for an unrecognized
filter. The motor warning depicts the 4 Pro housing.
[4 Pro warning and restart sequence](../walkthrough/alerts.md#4-pro)

[Capture method](README.md#capture-method) · [Current display walkthrough](../walkthrough/README.md)
