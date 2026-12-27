# Smartmi UI gallery

[ZA3](#za3) · [ZA4](#za4) · [ZA5](#za5) · [CA4](#ca4) · [Regenerate the gallery](#regenerate-the-gallery) · [Purifier OLED frames](UI_GALLERY.md)

**SIM** marks a view of the Rust [fan](FAN.md) or [humidifier](HUMIDIFIER.md)
running on a computer. The views show the effect of commands, simulated
inputs and restarts. The host draws the layout and icons. The [board maps](SMARTMI_BOARDS.md)
show what we know about the physical display buses. The mapping from bus
traffic to indicators on the appliances is still open.

## Reading a view

| ZA5 · stopped under lock | CA4 · before the first sample |
| :---: | :---: |
| ![ZA5 power off, saved speed 35 percent, timer cleared, controls locked](images/smartmi-f0/za5-stop.svg) | ![CA4 power off, target 70 percent, room readings and water unavailable](images/smartmi-f0/ca4-off.svg) |

The fan dial shows the speed request while running and the saved setting
while off. Shaft speed is a separate measurement. The timer shows minutes
and seconds, rounding a partial second up. The humidifier dial shows room
relative humidity (RH). A dash marks an unavailable reading. Water uses
the radio's raw 0–128 scale.

## ZA3

**Standing Fan 2 · 0013** · [Wind model](../mcu/apps/fan/src/wind.rs) · [Named commands](FAN.md#radio-property-reference)

At startup the saved speed is 1% and the radio reports gear 0. Write
`fan_level` 2, `angle` 60 and `poweroff_time` 90. Gear 2 selects the 35%
preset and the angle enables swing.

| Cold start | Three named writes |
| :---: | :---: |
| ![ZA3 in standby with a saved speed of 1 percent](images/smartmi-f0/za3-off.svg) | ![ZA3 straight wind at 35 percent with 60 degree swing and a 90 second timer](images/smartmi-f0/za3-straight.svg) |

Write `natural_level` 63 and advance the clock 30 seconds. The radio now
reports gear 3 while the exact speed stays at 63%. Inject a stall diagnosis.
The request and timer clear. **STALL** marks the pending
[notification](../sim/f0/scenarios/decision.rs) to the radio.

| Natural wind | Stall reported |
| :---: | :---: |
| ![ZA3 natural wind at 63 percent with one minute left](images/smartmi-f0/za3-natural.svg) | ![ZA3 stopped, speed 63 percent retained, no timer or active swing](images/smartmi-f0/za3-stall.svg) |

## ZA4

**Standing Fan 2S · 0013 and 0014** · [Panel actions](../mcu/apps/fan/src/panel.rs) · [Panel tests](../sim/f0/scenarios/panel.rs)

Select gear 3, set a 45-second timer and lock the panel. The running
session on 0014 ignores a stop while locked. Loading those preferences
on 0013 shows which settings survive a restart. Both revisions start
off with the timer cleared.

| 0014 · stop pressed under lock | 0013 · restored preferences |
| :---: | :---: |
| ![ZA4 locked at 74 percent with 45 seconds left](images/smartmi-f0/za4-locked.svg) | ![ZA4 restarted off and unlocked with 74 percent saved and timer cleared](images/smartmi-f0/za4-restart.svg) |

Now replay the **same locked session on 0014** twice. Only the stop input
changes. A held stop takes effect on unlock. Releasing it before unlock
leaves the request and timer running.

| Held through unlock | Released before unlock |
| :---: | :---: |
| ![ZA4 stopped with the timer cleared on unlock](images/smartmi-f0/za4-held.svg) | ![ZA4 still running at 74 percent with 45 seconds left after unlock](images/smartmi-f0/za4-released.svg) |

## ZA5

**0018 and 0024** · [Fan preferences](../mcu/apps/fan/src/settings.rs) · [Storage tests](../sim/f0/scenarios/storage.rs)

On 0024, send two speed actions and one swing action. Set a five-second
timer, then lock the controls. Another speed action leaves gear 2
unchanged. After 1.2 seconds the remaining 3.8 seconds read back as 4.
A stop still works under lock, as shown [above](#reading-a-view).

| Swing enabled | Speed pressed under lock |
| :---: | :---: |
| ![ZA5 at 35 percent with 120 degree swing and five seconds left](images/smartmi-f0/za5-swing.svg) | ![ZA5 at the same speed with lock active and four seconds displayed](images/smartmi-f0/za5-locked.svg) |

Restore the running session saved **before** the stop on each revision.
The candidate always starts off. Only 0018 restores the lock from this
interrupted session. See the [reference comparison](../sim/f0/comparison/README.md)
for the deliberate difference in power restoration.

| 0018 · lock retained | 0024 · lock cleared |
| :---: | :---: |
| ![ZA5 0018 restarts off with saved speed 35 percent and controls locked](images/smartmi-f0/za5-restart-0018.svg) | ![ZA5 0024 restarts off with saved speed 35 percent and controls unlocked](images/smartmi-f0/za5-restart-0024.svg) |

## CA4

**Evaporative Humidifier 2 · 0017** · [Control decision](../mcu/apps/humidifier/src/control.rs) · [UART scenarios](../sim/f0/scenarios/ca4.rs)

Switch on in automatic mode with the default 70% target. Supply a valid
water reading of 96 and a clear fault status. At 69% RH the controller
requests humidification. At 70% it withdraws that request. The power
setting stays on throughout.

| One point below target | At target |
| :---: | :---: |
| ![CA4 requests humidification at 69 percent RH](images/smartmi-f0/ca4-demand.svg) | ![CA4 reaches the 70 percent target with power still on](images/smartmi-f0/ca4-target.svg) |

Lower RH to 48% and set the water reading to zero. The empty tank blocks
the request. Injecting fault code 3 takes precedence over the empty tank.
The code is a test input. Its physical cause remains unknown.

| Empty tank | Same readings with fault 3 |
| :---: | :---: |
| ![CA4 empty at 48 percent RH with zero water](images/smartmi-f0/ca4-empty.svg) | ![CA4 displays fault 3 while the water reading remains zero](images/smartmi-f0/ca4-fault.svg) |

Clear the fault, restore water to 96 and withdraw the humidity sample.
Auto needs a reading to compare with the target. Manual level 2 can
request humidification with valid water and fault inputs alone.

| Auto · missing humidity | Manual · same observations |
| :---: | :---: |
| ![CA4 automatic mode has no RH sample and makes no request](images/smartmi-f0/ca4-missing.svg) | ![CA4 requests manual level 2 while RH is still unavailable](images/smartmi-f0/ca4-manual.svg) |

## Physical panel evidence

| Model | What the reference shows | What a physical comparison needs |
| --- | --- | --- |
| [ZA3 and ZA4](SMARTMI_BOARDS.md#fan-pin-map) | The response to a held stop depends on the lock state. | Identify the indicator wiring and match a visible change to each input. |
| [ZA5](SMARTMI_BOARDS.md#fan-pin-map) | A separate software I²C bus addresses `0x23`. | Map the writes to visible indicators for each revision. |
| [CA4](SMARTMI_BOARDS.md#ca4-pin-map) | A clock, data and strobe line carry a three-wire serial stream. | Identify the controller and match the transmitted bits to visible changes. |

The [panel scenarios](../sim/f0/scenarios/panel.rs) supply decoded fan
actions. They leave button polarity and hold duration open. Capturing
the display bus alone would still leave indicator positions unresolved.

## Regenerate the gallery

Run from the repository root with the [workspace toolchain](../mcu/rust-toolchain.toml).

```sh
cd mcu
cargo run --locked -p smartmi-gallery
cargo test --locked -p smartmi-gallery
```

The [sessions](../mcu/tools/smartmi-gallery/src/sessions.rs) call the two
application libraries directly with synthetic inputs. The [renderer](../mcu/tools/smartmi-gallery/src/view.rs)
reads back the decisions and radio properties, then fills an
[SVG template](../mcu/tools/smartmi-gallery/src/screen.svg.in). The
[test](../mcu/tools/smartmi-gallery/src/main.rs) regenerates each view
in memory and compares it with the published file. No reference image,
hardware or network service is needed to render a view.

The [CortexSim suite](../sim/f0/README.md) exercises the ARM code, UART
and simulated peripherals separately. The [OLED gallery](UI_GALLERY.md)
documents the display frames of the five OLED purifiers.
