# A walk through the purifier display

[By model](#explore-by-model) · [Readings](#readings) · [Modes](#mode-selection) · [Gestures](#animated-gestures) · [External sensors](#cooperative-auto-and-source-inspection) · [Alerts](#filter-and-alerts) · [Pairing](#pairing) · [Updates](#update-progress)

Follow a **3H** from startup to its first reading. The same screens appear
on Elite, 4, 4 Pro and Smartmi, with different buttons, indicators and
warning pictures. All examples come from the current firmware renderer.

## Startup

| Power on | Waiting for measurements |
| :---: | :---: |
| ![The logo brightens and its ring turns](../../images/3h/boot.gif) | ![Auto mode with dashes in the particle and climate fields](../../../sim/golden/ui/main_no_reading.png) |

The logo brightens, then the ring turns. Once the home screen appears,
dashes stand in for readings that have yet to arrive. A measured zero
appears as **0**.

## Readings

| Auto · 12 µg/m³ | Auto · 60 µg/m³ |
| :---: | :---: |
| ![PM2.5 at 12 and one lit segment](../../../sim/golden/ui/main_pm12.png) | ![PM2.5 at 60 and two lit segments](../../../sim/golden/ui/main_pm60.png) |

Read the screen from top to bottom.

- **12** is the PM2.5 concentration in µg/m³. The large digits always show PM2.5.
- The bar on the right fills as the reading rises. A label above it tells
  you when the bar represents **PM10**, **COARSE** or **TVOC**.
- The bottom row reads **22 °C**, **45%** relative humidity, Wi-Fi and
  **A** for Auto. The temperature and humidity come from this purifier.

[Follow a rising reading and see each bar](sensors.md) · [Wi-Fi and lock icons](controls.md#display-and-sound)

## Mode selection

| Tap the front key | Two seconds later |
| :---: | :---: |
| ![Large moon icon and Sleep label](../../../sim/golden/ui/mode_sleep.png) | ![Sleep mode with a PM2.5 reading of 8](../../../sim/golden/ui/main_sleep.png) |

On an awake 3H, tap the front touch key to advance from Auto to Sleep.
The mode fills the display for two seconds. The moon then appears in
the lower right. In Sleep, the screen goes dark ten seconds after the
last local input. A heart in that position means Favorite.

[See all modes](controls.md#operating-modes) · [Find the key on your model](../../apps/purifier/controls.md)

## Animated gestures

| Hold the front key | Hold the rear button |
| :---: | :---: |
| ![A ring fills around the power symbol](../../images/3h/power.gif) | ![A ring fills around the sound symbol](../../images/3h/sound.gif) |

On the **3H**, a ring appears after one second. Release the front key
after three seconds to change power. For sound, release the rear button
from three seconds to just before six. The loops show the hold phase.
Other models use [different keys and timings](../../apps/purifier/controls.md).

[Watch the remaining 3H holds](controls.md#3h-button-holds) · [Change brightness](controls.md#display-and-sound)

## Cooperative Auto and source inspection

| An external source takes over | Three seconds later |
| :---: | :---: |
| ![PM2.5 at 34 with a Matter mark in the header and 4 Pro in the footer](../../../sim/golden/ui/binding_coarse.png) | ![Local climate returns while external demand continues](../../../sim/golden/ui/binding_climate.png) |

Back in Auto, a compatible host can share readings from other rooms.
Here, **34** comes from ALPSTUGA. The **4 Pro** asks for more airflow,
so its name appears for three seconds. The Matter mark in the header
stays visible while an external source determines demand.

[See why 4 Pro wins and inspect the source pages](external-sources.md)

## Filter and alerts

| 7% remaining | 0% remaining |
| :---: | :---: |
| ![A nearly empty filter life gauge](../../../sim/golden/ui/filter_7.png) | ![Exhausted filter with a warning triangle](../../../sim/golden/ui/filter_0.png) |

| Filter unrecognized | Filter door open |
| :---: | :---: |
| ![Question mark inside the filter warning triangle](../../../sim/golden/ui/filter_unknown.png) | ![Open rear filter door on a 3H](../../../sim/golden/ui/3h_door.png) |

A **question mark** means the controller could not recognize the filter.
An empty gauge with **0%** means the recorded life is exhausted. An open
door or a blocked fan brings up a drawing of the affected part.

[Warnings by model](alerts.md) · [3H filter reset](controls.md#confirm-filter-reset-or-fan-restart) · [How filter life is calculated](../../apps/purifier/filter-life.md)

## Pairing

| Pairing window open | Code available |
| :---: | :---: |
| ![Matter mark replaces Wi-Fi at the bottom and a countdown appears](../../../sim/golden/ui/main_window.png) | ![Synthetic QR beside eleven zero digits and a countdown](../../../sim/golden/ui/qr_pairing.png) |

A compatible host can open a pairing window. The Matter mark appears
in the **bottom row** and a countdown shows how long the window will
remain open. If the host supplies a code, the QR page takes over.
The sample uses all zeros and cannot pair a device.

[Manual codes, timers and Identify](controls.md#pairing-and-identify)

## Update progress

| Waiting for a percentage | ESP32 at 42% |
| :---: | :---: |
| ![Update arrow with an empty outline](../../../sim/golden/ui/update_unknown.png) | ![Update arrow above a partially filled bar marked 42 percent](../../../sim/golden/ui/update.png) |

During an **ESP32 update**, the outline stays empty until the host sends
a percentage. The display holds the highest reported step in that session.
Time alone never fills the bar. The [MCU transfer](../../firmware/update-entry.md) has its own sequence.

[What each update phase means](../../apps/purifier/oled.md#update-progress)

## Explore by model

| Model | Buttons | Warnings |
| --- | --- | --- |
| 3H | [Touch and rear](../../apps/purifier/controls.md#3h) | [3H](alerts.md#3h) |
| Elite | [Power, Mode, Plasma and rear](../../apps/purifier/controls.md#elite-4-and-4-pro) | [Elite](alerts.md#elite) |
| 4 and 4 Pro | [Power, Mode and rear](../../apps/purifier/controls.md#elite-4-and-4-pro) | [4](alerts.md#4) · [4 Pro](alerts.md#4-pro) |
| Smartmi | [Front, rear and gestures](../../apps/purifier/controls.md#smartmi) | [Smartmi](alerts.md#smartmi) |

**3C and 4 Lite** use [segment displays](../../apps/purifier/controls.md#3c-and-4-lite).
Their digits show local PM2.5. The 4 Lite also shows temperature and
relative humidity. Both use a flashing row of dashes for Identify.

[Compare with the original Xiaomi screens](../comparison/README.md) · [How the frames were produced](rendering.md) · [Back to startup](#startup)
