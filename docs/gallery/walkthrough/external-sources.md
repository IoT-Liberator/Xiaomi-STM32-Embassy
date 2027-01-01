# When another room drives Auto

[Display walkthrough](README.md) · [Readings](sensors.md) · [Controls](controls.md) · [Sources](external-sources.md) · [Warnings](alerts.md)

## Why does 4 Pro appear below 34?

A 3H is running in Auto with two external sources. The local reading
is 12. ALPSTUGA reports 34. A 4 Pro reports 20 and a higher concentration
of larger particles. The three readings play different roles.

| A new source wins | The local climate returns |
| :---: | :---: |
| ![34 above the name 4 Pro and three COARSE segments](../../../sim/golden/ui/binding_coarse.png) | ![34 with 22 degrees Celsius and 45 percent humidity](../../../sim/golden/ui/binding_climate.png) |

1. **34** is the highest fresh PM2.5 concentration. It comes from ALPSTUGA.
2. **COARSE** uses two readings from the 4 Pro. Its PM10 is 80 and its
   PM2.5 is 20. The controller calculates `(80 − 20) × 13 / 20 = 39`.
3. **4 Pro** appears for three seconds because this index sets the speed
   floor. An updated reading from the same source leaves the timer alone.

| Remove 4 Pro | Return to local control |
| :---: | :---: |
| ![ALPSTUGA now sets Auto demand at 34](../../../sim/golden/ui/binding_alpstuga.png) | ![12 with Local and no external source mark](../../../sim/golden/ui/binding_local.png) |

If 4 Pro leaves the session, ALPSTUGA takes over. Clear the remaining
external readings and the display briefly says **Local**. The Matter
mark disappears. The purifier continues to measure its own air.

| Ionizer requested | Plasma and UV requested |
| :---: | :---: |
| ![4 Pro with the Matter mark beside its ionizer icon](../../../sim/golden/ui/binding_ionizer.png) | ![Elite with the Matter mark beside its treatment icons](../../../sim/golden/ui/binding_plasma_uv.png) |

## Compare the rooms

A compatible host can start one pass through the available pollutants
in Auto while the screen is awake and unlocked. Each page lasts three
seconds. A bright line marks the maximum across all pages for that
pollutant. A dash means no fresh reading.

| PM2.5 | TVOC in ppb |
| :---: | :---: |
| ![ALPSTUGA supplies the largest PM2.5 reading](../../../sim/golden/ui/binding_compare_pm25.png) | ![Test monitor supplies 125 ppb](../../../sim/golden/ui/binding_compare_tvoc.png) |

| PM10 | PM1 |
| :---: | :---: |
| ![Test monitor supplies PM10](../../../sim/golden/ui/binding_compare_pm10.png) | ![Test monitor supplies PM1](../../../sim/golden/ui/binding_compare_pm1.png) |

The PM2.5 page uses the two sources above. The other three examples
replace 4 Pro with a synthetic six-channel monitor. Pages show up to
three sources, local first, then external sources in slot order.
A newly registered source can take an earlier slot that became free.
A local gas index cannot enter a comparison in ppb.

## Inspect one sensor

| ALPSTUGA | 4 Pro |
| :---: | :---: |
| ![PM2.5, temperature and relative humidity](../../../sim/golden/ui/binding_details_alpstuga.png) | ![PM2.5, PM10 and PM1](../../../sim/golden/ui/binding_details_four_pro.png) |

| Six channels | Four-digit reading |
| :---: | :---: |
| ![Particle concentrations, TVOC, temperature and humidity](../../../sim/golden/ui/binding_six_channels.png) | ![ALPSTUGA reports PM2.5 of 1234 on the home screen](../../../sim/golden/ui/binding_four_digits.png) |

The age at the top belongs to the oldest valid reading shown. A detail
tour advances every three seconds. A single selected source stays up
for five seconds. Pressing a key ends the tour and performs the usual
action. Pairing, countdowns, prompts, faults, alerts and updates take priority.

The five OLED profiles can use up to eight external sources. The 3C and
4 Lite can use three for Auto and keep their digits local. They have no
inspection pages. [Host commands and freshness](../../protocols/service-91/external-air.md)

[Back to the walkthrough](README.md) · [How the frames were produced](rendering.md)
