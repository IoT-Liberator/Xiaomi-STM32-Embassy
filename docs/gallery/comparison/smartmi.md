# Smartmi · Original and current displays

[Comparison index](README.md) · [3H](3h.md) · [Elite](elite.md) · [4](4.md) · [4 Pro](4-pro.md) · **Smartmi**

**ZA1 · Xiaomi v21** · [Home screen](#home-screen) · [Modes](#modes) · [Warnings](#filter-and-warnings)

The original draws a horizontal TVOC gauge. The current renderer uses
the same right-hand bar as the other OLED models. In the original firmware
the PM2.5 label can pulse at high values. The current label stays steady.
Both interfaces use Auto, Sleep and Favorite.

## Home screen

| Screen | Xiaomi v21 | Current renderer |
| --- | :---: | :---: |
| Startup | ![Smartmi original Startup](../../images/smartmi/xiaomi/boot.png) | ![Smartmi current Startup](../../../sim/golden/ui/boot.png) |
| Auto · 12 | ![Smartmi original Auto · 12](../../images/smartmi/xiaomi/auto-12.png) | ![Smartmi current Auto · 12](../../../sim/golden/ui/za1_main.png) |
| Auto · 60 | ![Smartmi original Auto · 60](../../images/smartmi/xiaomi/auto-60.png) | ![Smartmi current Auto · 60](../../../sim/golden/ui/main_pm60.png) |
| Auto · 130 | ![Smartmi original Auto · 130](../../images/smartmi/xiaomi/auto-130.png) | ![Smartmi current Auto · 130](../../../sim/golden/ui/main_pm130.png) |
| Auto · 300 | ![Smartmi original Auto · 300](../../images/smartmi/xiaomi/auto-300.png) | ![Smartmi current Auto · 300](../../../sim/golden/ui/main_pm300.png) |
| Wi-Fi setup | ![Smartmi original Wi-Fi setup](../../images/smartmi/xiaomi/network-unprovisioned.png) | ![Smartmi current Wi-Fi setup](../../../sim/golden/ui/net_unprovisioned.png) |

The Auto rows use matching PM2.5 values in µg/m³. The first current
Auto scene shows the Smartmi layout. The higher readings use the shared
fine-particle view. The original hides the Wi-Fi symbol before setup. The current icon adds an exclamation mark.

### Secondary reading

| Screen | Xiaomi v21 | Current renderer |
| --- | :---: | :---: |
| Bar layout | ![Smartmi original Bar layout](../../images/smartmi/xiaomi/second-reading.png) | ![Smartmi current high particle reading with TVOC](../../../sim/golden/ui/za1_main_high.png) |

The original example shows PM2.5 of 6 and 48% humidity. The current
example uses PM2.5 of 135 to show the TVOC bar. Compare the placement
of the gauge. The two examples use different inputs.
[How the bar is chosen](../walkthrough/sensors.md)

## Modes

The current selection preview includes the mode name. The smaller
symbol stays in the footer while the appliance runs.

| Screen | Xiaomi v21 | Current renderer |
| --- | :---: | :---: |
| Auto | ![Smartmi original Auto](../../images/smartmi/xiaomi/mode-auto.png) | ![Smartmi current Auto](../../../sim/golden/ui/mode_auto.png) |
| Sleep | ![Smartmi original Sleep](../../images/smartmi/xiaomi/mode-sleep.png) | ![Smartmi current Sleep](../../../sim/golden/ui/mode_sleep.png) |
| Favorite | ![Smartmi original Favorite](../../images/smartmi/xiaomi/mode-favorite.png) | ![Smartmi current Favorite](../../../sim/golden/ui/mode_favorite.png) |

### While running

| Screen | Xiaomi v21 | Current renderer |
| --- | :---: | :---: |
| Sleep | ![Smartmi original Sleep](../../images/smartmi/xiaomi/sleep-8.png) | ![Smartmi current Sleep](../../../sim/golden/ui/main_sleep.png) |
| Favorite | ![Smartmi original Favorite](../../images/smartmi/xiaomi/favorite-12.png) | ![Smartmi current Favorite](../../../sim/golden/ui/main_favorite.png) |

## Filter and warnings

| Screen | Xiaomi v21 | Current renderer |
| --- | :---: | :---: |
| Full | ![Smartmi original Full](../../images/smartmi/xiaomi/filter100.png) | ![Smartmi current Full](../../../sim/golden/ui/filter_100.png) |
| Low | ![Smartmi original Low](../../images/smartmi/xiaomi/filter-low.png) | ![Smartmi current 7% filter life](../../../sim/golden/ui/filter_7.png) |
| Empty | ![Smartmi original Empty](../../images/smartmi/xiaomi/filter0.png) | ![Smartmi current Empty](../../../sim/golden/ui/filter_0.png) |
| Filter check | ![Smartmi original Filter check](../../images/smartmi/xiaomi/filter-warning.png) | ![Smartmi current Filter check](../../../sim/golden/ui/filter_unknown.png) |
| Fan fault | ![Smartmi original Fan fault](../../images/smartmi/xiaomi/motor-error.png) | ![Smartmi current Fan fault](../../../sim/golden/ui/za1_fan.png) |
| Child lock | ![Smartmi original Child lock](../../images/smartmi/xiaomi/lock.png) | ![Smartmi current Child lock](../../../sim/golden/ui/note_child_lock.png) |
| Unlocked | ![Smartmi original Unlocked](../../images/smartmi/xiaomi/unlock.png) | ![Smartmi current Unlocked](../../../sim/golden/ui/note_unlocked.png) |

The low-life examples show 4% in the original and 7% in the current renderer.
The current filter warning uses a question mark for an unrecognized
filter. The motor warning depicts the Smartmi housing.
[Smartmi warning and restart sequence](../walkthrough/alerts.md#smartmi)

[Capture method](README.md#capture-method) · [Current display walkthrough](../walkthrough/README.md)
