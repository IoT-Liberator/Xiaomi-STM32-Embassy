# Filter and motor warnings

[Display walkthrough](README.md) · [Readings](sensors.md) · [Controls](controls.md) · [Sources](external-sources.md) · [Warnings](alerts.md)

[Filter status](#filter-status) · [3H](#3h) · [Elite](#elite) · [4](#4) · [4 Pro](#4-pro) · [Smartmi](#smartmi)

## Filter status

| Full | Partly used |
| :---: | :---: |
| ![Filter with 100 percent remaining](../../../sim/golden/ui/filter_100.png) | ![Filter with 79 percent remaining](../../../sim/golden/ui/filter_79.png) |

| Low | Exhausted |
| :---: | :---: |
| ![Filter with 7 percent remaining](../../../sim/golden/ui/filter_7.png) | ![Filter with 0 percent remaining](../../../sim/golden/ui/filter_0.png) |

| Unrecognized filter | Reset hold on 3H |
| :---: | :---: |
| ![Filter with a question mark](../../../sim/golden/ui/filter_unknown.png) | ![Circular arrow and a partial ring around the filter](../../../sim/golden/ui/hold_reset_filter.png) |

The gauge shows **life remaining**. A question mark means the device
could not recognize the filter. A circular arrow appears during an
[explicit reset](controls.md#confirm-filter-reset-or-fan-restart).
[How the controller counts use](../../apps/purifier/filter-life.md)

## Reading a warning

The triangle marks a warning. A close-up of the fan identifies a motor
fault. A drawing of a removable panel identifies an open contact.
The progress ring and the circular arrow belong to a restart request.
On the fault screen with the contacts closed, hold the key listed for
your model for at least three seconds, then release. Press that key again
before five seconds elapse to confirm. Another key or timeout cancels.

## 3H

The rear filter door is the only removable panel shown in these alerts.
Use the [front touch key](../../apps/purifier/controls.md#3h) for the [restart sequence](#reading-a-warning).

| Filter door open | Motor fault |
| :---: | :---: |
| ![3H open contact](../../../sim/golden/ui/3h_door.png) | ![3H blocked fan](../../../sim/golden/ui/3h_fan.png) |

| Hold | Confirmation |
| :---: | :---: |
| ![3H fan restart hold](../../../sim/golden/ui/3h_hold_restart_fan.png) | ![3H fan restart confirmation](../../../sim/golden/ui/3h_confirm_restart.png) |

## Elite

The warning shows the raised round cover. The lightning bolt and UV label on
the home screen show which stages are requested. The controller inhibits both
when the contact reports an opening.
Use the [Mode key](../../apps/purifier/controls.md#elite-4-and-4-pro) for the [restart sequence](#reading-a-warning).

| Top cover open | Motor fault |
| :---: | :---: |
| ![Elite open contact](../../../sim/golden/ui/elite_cover.png) | ![Elite blocked fan](../../../sim/golden/ui/elite_fan.png) |

| Hold | Confirmation |
| :---: | :---: |
| ![Elite fan restart hold](../../../sim/golden/ui/elite_hold_restart_fan.png) | ![Elite fan restart confirmation](../../../sim/golden/ui/elite_confirm_restart.png) |

## 4

Check the picture for a lifted top cover or an open filter door.
Use the [Mode key](../../apps/purifier/controls.md#elite-4-and-4-pro) for the [restart sequence](#reading-a-warning).

| Filter door open | Top cover open |
| :---: | :---: |
| ![4 rear door open](../../../sim/golden/ui/4_door.png) | ![4 cover raised](../../../sim/golden/ui/4_cover.png) |

| Motor fault | Hold | Confirmation |
| :---: | :---: | :---: |
| ![4 blocked fan](../../../sim/golden/ui/4_fan.png) | ![4 restart hold](../../../sim/golden/ui/4_hold_restart_fan.png) | ![4 fan restart confirmation](../../../sim/golden/ui/4_confirm_restart.png) |

## 4 Pro

The top cover lifts away from the grille. The door warning shows the rear panel pulled back.
Use the [Mode key](../../apps/purifier/controls.md#elite-4-and-4-pro) for the [restart sequence](#reading-a-warning).

| Filter door open | Top cover open |
| :---: | :---: |
| ![4 Pro rear door open](../../../sim/golden/ui/4pro_door.png) | ![4 Pro cover raised](../../../sim/golden/ui/4pro_cover.png) |

| Motor fault | Hold | Confirmation |
| :---: | :---: | :---: |
| ![4 Pro blocked fan](../../../sim/golden/ui/4pro_fan.png) | ![4 Pro restart hold](../../../sim/golden/ui/4pro_hold_restart_fan.png) | ![4 Pro fan restart confirmation](../../../sim/golden/ui/4pro_confirm_restart.png) |

## Smartmi

The cylindrical housing distinguishes the Smartmi warning. The separate rear key controls brightness.
Use the [front key](../../apps/purifier/controls.md#smartmi) for the [restart sequence](#reading-a-warning).

| Filter door open | Motor fault |
| :---: | :---: |
| ![Smartmi open contact](../../../sim/golden/ui/za1_door.png) | ![Smartmi blocked fan](../../../sim/golden/ui/za1_fan.png) |

| Hold | Confirmation |
| :---: | :---: |
| ![Smartmi fan restart hold](../../../sim/golden/ui/za1_hold_restart_fan.png) | ![Smartmi fan restart confirmation](../../../sim/golden/ui/za1_confirm_restart.png) |

[Back to the walkthrough](README.md) · [How the frames were produced](rendering.md)
