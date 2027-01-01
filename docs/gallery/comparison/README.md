# Comparing the original and current OLED interfaces

[Current display walkthrough](../walkthrough/README.md) · [Display behavior](../../apps/purifier/oled.md) · [Tests on real units](../../validation/units.md)

Compare a single purifier at a time. Each study pairs historical Xiaomi
display captures with examples from the current renderer. The pages cover
all **121 original captures** across five OLED panels.

| Model | Original MCU | What to look for |
| --- | --- | --- |
| [3H](3h.md) | v17 | Digit padding, filter warnings and the update notice |
| [Elite](elite.md) | v57 | Header layout, plasma, UV and the top cover |
| [4](4.md) | v23 | Ionizer position, temperature and mode previews |
| [4 Pro](4-pro.md) | v27 | Secondary reading, fan picture and filter life |
| [Smartmi](smartmi.md) | v21 | Gas gauge, three modes and low filter life |

## What changes on the home screen

| Xiaomi 3H v17 | Current 3H |
| :---: | :---: |
| ![Original 3H reading padded to 012](../../images/3h/xiaomi/auto-12.png) | ![Current 3H reading of 12 with a particle label and bar](../../../sim/golden/ui/main_pm12.png) |

At the same PM2.5 concentration the current interface removes leading
zeros. All five profiles use the same positions for PM2.5, the bar and
the footer. The fitted hardware determines which indicators appear.
The cabinet drawings still match each model.

## How to read the comparisons

- The left image is the original display. The right image is the current
  renderer. Compare the layout and the indicated state. Temperatures,
  enabled functions and secondary readings can differ between examples.
- Only captured states appear in the original column. A missing capture
  says nothing about whether the appliance supports that state.
- A [renderer example](../walkthrough/rendering.md) demonstrates drawing.
  [Simulator tests](../../simulation/README.md) and [physical runs](../../validation/units.md) provide
  separate evidence of behavior.

## Capture method

The 3H reference follows the simulated SPI display path with synthetic
inputs. Its startup sequence also matches an independent emulator capture.
The 3H unlock screen and the captures for Elite, 4, 4 Pro and Smartmi come
from the original applications running from their vectors in CortexSim.
These are screen outputs. The repository contains no manufacturer
firmware or font files.

The [3C and 4 Lite](../../apps/purifier/controls.md#3c-and-4-lite) use fixed segments and
have no corresponding 128 × 96 frame.

[Current gallery](../walkthrough/README.md) · [Hardware profiles](../../apps/purifier/README.md)
