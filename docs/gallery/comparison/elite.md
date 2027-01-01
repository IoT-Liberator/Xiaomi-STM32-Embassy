# Elite · Original and current displays

[Comparison index](README.md) · [3H](3h.md) · **Elite** · [4](4.md) · [4 Pro](4-pro.md) · [Smartmi](smartmi.md)

**MEB1 · Xiaomi v57** · [Home screen](#home-screen) · [Modes](#modes) · [Warnings](#filter-and-warnings)

The original places connectivity and treatment icons above a horizontal
rule. The current renderer keeps plasma and UV beside the particle label
and moves Wi-Fi and mode below the reading.

## Home screen

| Screen | Xiaomi v57 | Current renderer |
| --- | :---: | :---: |
| Startup | ![Elite original Startup](../../images/elite/xiaomi/boot.png) | ![Elite current Startup](../../../sim/golden/ui/boot.png) |
| Auto · 12 | ![Elite original Auto · 12](../../images/elite/xiaomi/auto-12.png) | ![Elite current Auto · 12](../../../sim/golden/ui/elite_main.png) |
| Auto · 60 | ![Elite original Auto · 60](../../images/elite/xiaomi/auto-60.png) | ![Elite current Auto · 60](../../../sim/golden/ui/main_pm60.png) |
| Auto · 130 | ![Elite original Auto · 130](../../images/elite/xiaomi/auto-130.png) | ![Elite current Auto · 130](../../../sim/golden/ui/main_pm130.png) |
| Auto · 300 | ![Elite original Auto · 300](../../images/elite/xiaomi/auto-300.png) | ![Elite current Auto · 300](../../../sim/golden/ui/main_pm300.png) |
| Wi-Fi setup | ![Elite original Wi-Fi setup](../../images/elite/xiaomi/network-unprovisioned.png) | ![Elite current Wi-Fi setup](../../../sim/golden/ui/net_unprovisioned.png) |

The Auto rows use matching PM2.5 values in µg/m³. The first current
Auto scene shows the Elite layout. The higher readings use the shared
fine-particle view. The original hides the Wi-Fi symbol before setup. The current icon adds an exclamation mark.

### Secondary reading

| Screen | Xiaomi v57 | Current renderer |
| --- | :---: | :---: |
| Bar layout | ![Elite original Bar layout](../../images/elite/xiaomi/second-reading.png) | ![Elite current high particle reading with COARSE](../../../sim/golden/ui/elite_main_high.png) |

The original example shows PM2.5 of 6 and 48% humidity. The current
example uses PM2.5 of 135 to show the COARSE bar. Compare the placement
of the gauge. The two examples use different inputs.
[How the bar is chosen](../walkthrough/sensors.md)

## Modes

The current selection preview includes the mode name. The smaller
symbol stays in the footer while the appliance runs.

| Screen | Xiaomi v57 | Current renderer |
| --- | :---: | :---: |
| Auto | ![Elite original Auto](../../images/elite/xiaomi/mode-auto.png) | ![Elite current Auto](../../../sim/golden/ui/mode_auto.png) |
| Sleep | ![Elite original Sleep](../../images/elite/xiaomi/mode-sleep.png) | ![Elite current Sleep](../../../sim/golden/ui/mode_sleep.png) |
| Favorite | ![Elite original Favorite](../../images/elite/xiaomi/mode-favorite.png) | ![Elite current Favorite](../../../sim/golden/ui/mode_favorite.png) |
| Level 1 | ![Elite original Level 1](../../images/elite/xiaomi/mode-manual1.png) | ![Elite current Level 1](../../../sim/golden/ui/mode_level1.png) |
| Level 2 | ![Elite original Level 2](../../images/elite/xiaomi/mode-manual2.png) | ![Elite current Level 2](../../../sim/golden/ui/mode_level2.png) |
| Level 3 | ![Elite original Level 3](../../images/elite/xiaomi/mode-manual3.png) | ![Elite current Level 3](../../../sim/golden/ui/mode_level3.png) |

### While running

| Screen | Xiaomi v57 | Current renderer |
| --- | :---: | :---: |
| Sleep | ![Elite original Sleep](../../images/elite/xiaomi/sleep-8.png) | ![Elite current Sleep](../../../sim/golden/ui/main_sleep.png) |
| Favorite | ![Elite original Favorite](../../images/elite/xiaomi/favorite-12.png) | ![Elite current Favorite](../../../sim/golden/ui/main_favorite.png) |
| Level 1 | ![Elite original Level 1](../../images/elite/xiaomi/manual1-12.png) | ![Elite current Level 1](../../../sim/golden/ui/main_level1.png) |
| Level 2 | ![Elite original Level 2](../../images/elite/xiaomi/level2-12.png) | ![Elite current Level 2](../../../sim/golden/ui/main_level2.png) |
| Level 3 | ![Elite original Level 3](../../images/elite/xiaomi/manual3-12.png) | ![Elite current Level 3](../../../sim/golden/ui/main_level3.png) |

### Plasma and UV

| Screen | Xiaomi v57 | Current renderer |
| --- | :---: | :---: |
| Plasma on | ![Elite original Plasma on](../../images/elite/xiaomi/plasma-on.png) | ![Elite current Plasma on](../../../sim/golden/ui/elite_plasma_on.png) |
| Plasma off | ![Elite original Plasma off](../../images/elite/xiaomi/plasma-off.png) | ![Elite current Plasma off](../../../sim/golden/ui/elite_plasma_off.png) |
| UV off | ![Elite original UV off](../../images/elite/xiaomi/uv-off.png) | ![Elite current UV off](../../../sim/golden/ui/elite_uv_off.png) |

The Plasma key triggers the corresponding feedback. The full-screen UV
symbol is a renderer example. The main screen shows the UV icon when UV is requested.

## Filter and warnings

| Screen | Xiaomi v57 | Current renderer |
| --- | :---: | :---: |
| Full | ![Elite original Full](../../images/elite/xiaomi/filter100.png) | ![Elite current Full](../../../sim/golden/ui/filter_100.png) |
| Filter check | ![Elite original Filter check](../../images/elite/xiaomi/filter-warning.png) | ![Elite current Filter check](../../../sim/golden/ui/filter_unknown.png) |
| Cover open | ![Elite original Cover open](../../images/elite/xiaomi/lid.png) | ![Elite current Cover open](../../../sim/golden/ui/elite_cover.png) |
| Fan fault | ![Elite original Fan fault](../../images/elite/xiaomi/motor-error.png) | ![Elite current Fan fault](../../../sim/golden/ui/elite_fan.png) |
| Child lock | ![Elite original Child lock](../../images/elite/xiaomi/lock.png) | ![Elite current Child lock](../../../sim/golden/ui/note_child_lock.png) |
| Unlocked | ![Elite original Unlocked](../../images/elite/xiaomi/unlock.png) | ![Elite current Unlocked](../../../sim/golden/ui/note_unlocked.png) |

The current filter warning uses a question mark for an unrecognized
filter. The motor warning depicts the Elite housing.
[Elite warning and restart sequence](../walkthrough/alerts.md#elite)

[Capture method](README.md#capture-method) · [Current display walkthrough](../walkthrough/README.md)
