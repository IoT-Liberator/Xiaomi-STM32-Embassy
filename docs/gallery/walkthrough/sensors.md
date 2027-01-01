# Reading the air quality bar

[Display walkthrough](README.md) · [Readings](sensors.md) · [Controls](controls.md) · [Sources](external-sources.md) · [Warnings](alerts.md)

## Follow a rising PM2.5 reading

With fine particles alone, the four segments follow PM2.5. Watch the
right edge while the number rises. The font narrows for four digits.

| 12 µg/m³ | 60 µg/m³ |
| :---: | :---: |
| ![One lit segment at 12](../../../sim/golden/ui/main_pm12.png) | ![Two lit segments at 60](../../../sim/golden/ui/main_pm60.png) |

| 130 µg/m³ | 300 µg/m³ |
| :---: | :---: |
| ![Three lit segments at 130](../../../sim/golden/ui/main_pm130.png) | ![Four lit segments at 300](../../../sim/golden/ui/main_pm300.png) |

| Four digits | No reading |
| :---: | :---: |
| ![PM2.5 of 1200 with smaller digits](../../../sim/golden/ui/main_pm1200.png) | ![Dashes and no bar](../../../sim/golden/ui/main_no_reading.png) |

### Temperature units

| Below freezing | Fahrenheit |
| :---: | :---: |
| ![Minus five degrees Celsius and 100 percent relative humidity](../../../sim/golden/ui/main_cold.png) | ![Seventy-two degrees Fahrenheit](../../../sim/golden/ui/main_fahrenheit.png) |

## When another channel is available

The next examples keep **PM2.5 at 20 µg/m³**. The installed sensor and
the channel driving Auto determine the bar. A different bar leaves the
large number alone.

| Fine particles only | PM10 available |
| :---: | :---: |
| ![H43 with one PM2.5 segment](../../../sim/golden/ui/bar_pm25_20.png) | ![H42 with PM10 of 80 and three segments](../../../sim/golden/ui/bar_pm10_80_ionizer.png) |

The first sensor supplies fine particles. The second also supplies PM10.
Here its PM10 value of 80 µg/m³ lights three segments.
[Local display priorities and thresholds](../../apps/purifier/oled.md#main-screen)

### Coarse particles

| COARSE 39 | COARSE 8 |
| :---: | :---: |
| ![Three coarse index segments](../../../sim/golden/ui/bar_coarse_39.png) | ![One coarse index segment](../../../sim/golden/ui/bar_coarse_8.png) |

**COARSE is a unitless index.** Both examples use the same test inputs
on the H44 wire. One format derives 39 from PM10 and PM2.5. The other
supplies 8 directly. The PM10 field still carries 80 in both cases.

| Ionizer · 39 | Ionizer · 8 |
| :---: | :---: |
| ![4 and 4 Pro with three segments](../../../sim/golden/ui/bar_coarse_39_ionizer.png) | ![4 and 4 Pro with one segment](../../../sim/golden/ui/bar_coarse_8_ionizer.png) |

| Plasma and UV · 39 | Plasma and UV · 8 |
| :---: | :---: |
| ![Elite with three segments](../../../sim/golden/ui/bar_coarse_39_plasma_uv.png) | ![Elite with one segment](../../../sim/golden/ui/bar_coarse_8_plasma_uv.png) |

The 4 and 4 Pro produce identical pixels for these inputs. The icons
show the requested treatment stages. Any OLED profile with a matching
sensor can show a coarse index.

### Gas readings and Auto

| Gas sets fan demand | Local gas index |
| :---: | :---: |
| ![TVOC with four demand segments](../../../sim/golden/ui/bar_tvoc_auto_350.png) | ![TVOC with three index segments](../../../sim/golden/ui/bar_tvoc_350.png) |

Both Smartmi examples use a gas index of 350. When gas drives Auto,
the bar shows the requested speed as a fraction of the allowed maximum.
Here it exceeds 75%, so all four segments light. With particle-only
control and no coarse index, the local gas scale lights three.
[Gas and particle response](../../apps/purifier/auto-curve.md) · [Test inputs](rendering.md#sensor-examples)

## Indicators on each panel

These are example combinations of readings and treatment requests.
The first column uses PM2.5 of 12 and the second uses 135.

| 12 µg/m³ | 135 µg/m³ |
| :---: | :---: |
| **4**<br>![4 at 12](../../../sim/golden/ui/4_main.png) | ionizer<br>![4 at 135](../../../sim/golden/ui/4_main_high.png) |
| **4 Pro**<br>![4 Pro at 12](../../../sim/golden/ui/4pro_main.png) | ionizer and COARSE<br>![4 Pro at 135](../../../sim/golden/ui/4pro_main_high.png) |
| **Elite**<br>![Elite at 12](../../../sim/golden/ui/elite_main.png) | plasma, UV and COARSE<br>![Elite at 135](../../../sim/golden/ui/elite_main_high.png) |
| **Smartmi**<br>![Smartmi at 12](../../../sim/golden/ui/za1_main.png) | local TVOC index<br>![Smartmi at 135](../../../sim/golden/ui/za1_main_high.png) |

For 3H, see [the first Auto screen](README.md#readings).
To follow another room's influence on demand, open [external sources](external-sources.md).

[Back to the walkthrough](README.md) · [How the frames were produced](rendering.md)
