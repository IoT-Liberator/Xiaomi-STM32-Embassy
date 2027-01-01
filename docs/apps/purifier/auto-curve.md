# AutoCurve

All seven purifiers compute Auto demand locally. The first valid observation
can move the fan without a Wi-Fi processor, cloud connection or parameter write.
All eight board profiles expose
[service 91](../../protocols/service-91/README.md#5-curves-and-conditional-settings) for tuning.

The [OLED startup scenarios](../../../sim/cortexsim/tests/startup.rs) and
[segment panel scenarios](../../../sim/cortexsim/tests/segmented.rs) exercise
a local start with a silent radio. From power off, they press the power key,
wait 22 seconds after release at 74 µg/m³, check the calibrated timer output
and open the filter contact. The radio sends zero replies throughout.
The separate [UART comparison](../../../sim/comparison/README.md) includes a
responsive peer in both offline and cloud states.

## 1. Normal operation across products

The [shared Auto response](../../../mcu/crates/purifier-core/src/curve.rs)
uses the six factory speeds of Elite as a reference. A reference speed
`r` becomes `minimum + round((maximum − minimum) × (r − 470) / 1230)`.
The endpoints are the local motor's usable Auto range. Positive halves
round up. The fractions below are rounded for display only.

| Input | First | Second | Third | Fourth | Fifth | Sixth |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Fraction of usable span | 0% | 34.96% | 55.28% | 63.41% | 75.61% | 100% |
| PM2.5 (µg/m³) | 0 | 20 | 35 | 55 | 100 | 150 |
| Coarse index, inclusive | 1–8 | 9–16 | 17–24 | 25–32 | 33–41 | 42–100 |
| Local VOC index | ≤150 | 200 | 250 | 300 | 350 | ≥400 |
| Measured TVOC (ppb) | ≤250 | 500 | 750 | 1000 | 1500 | ≥2000 |

The [product motor tables](../../products/purifier/README.md) preserve the
factory levels used by storage, MIIO and custom Sleep curves. The
[controller](../../../mcu/crates/purifier-core/src/profile.rs) derives the
nominal Auto targets below from the two endpoints when loading calibration.
For example, the [3H factory table](../../../mcu/products/purifier/mb3/motor.rs)
has intermediate levels of 770, 1,300, 1,600 and 1,900 RPM. The reference Auto
curve uses only the endpoints and the common response above.

| Profile | Auto targets in RPM | Default Sleep in RPM |
| --- | --- | ---: |
| 3H reference | 390, 1005, 1363, 1506, 1721, 2150 | 390 |
| Elite | 470, 900, 1150, 1250, 1400, 1700 | 470 |
| 4 | 450, 992, 1307, 1433, 1622, 2000 | 450 |
| 4 Pro | 490, 896, 1131, 1226, 1367, 1650 | 490 |
| Smartmi | 420, 1025, 1376, 1517, 1728, 2150 | 420 |
| 3C, both profiles | 388, 952, 1279, 1410, 1607, 2000 | 388 |
| 4 Lite | 420, 936, 1236, 1356, 1536, 1896 | 420 |

On 3H, the [unit calibration](../../../mcu/apps/purifier/src/storage/settings/calibration.rs)
supplies the first and last nominal RPM levels. The board profile supplies
the same reference targets when an EEPROM image is unavailable. The [TIM5
driver](../../drivers/motors/contacts-and-feedback.md#worked-example-with-the-3h-reference-calibration)
converts RPM to whole fan-clock Hz. [Service 91](../../protocols/service-91/README.md#5-curves-and-conditional-settings) preserves nominal RPM. The stored air quality
threshold remains writable at `13:6` for factory MIIO reporting.
Auto, default lamp bands and filter wear use the shared limits.

### Which reading controls Auto?

Each fresh [coarse index](../../drivers/sensors/particles.md#h44-secondary-channel) selects
a minimum from the same row of speeds. On Elite, PM2.5 of 20 gives 900 RPM
and an index of 39 raises that to 1400 RPM. A local H44 can supply a direct
index. [Cooperative Auto](../../protocols/service-91/external-air.md#encoding) derives an index from
the latest valid PM10 and PM2.5 concentrations of **one source**, even when
their reports arrive separately. Both must still be valid. Expiry of either
removes that source's floor. PM1 and standalone PM10 do not request speed.

The [gas response](../../../mcu/crates/external-air/src/gas.rs) interpolates
linearly between its own anchors. The local adaptive index and TVOC in
ppb have separate scales. Each yields a speed request. Comparing these
requests requires no conversion of an adaptive index to ppb. The gas
thresholds are controller settings for evaluation with activated carbon
filters. They do not establish exposure limits or gas removal performance.
The [service 91 host](../../protocols/service-91/external-air.md) can disable or enable this contribution
with the two-byte body `[2, 0]` or `[2, 1]` on `91:57` until reset.
Filter tag availability has no effect on speed. The external sensor transport
accepts three sources on segment boards and eight on OLED boards. [Local gas sensing](../../drivers/sensors/climate.md#optional-gas-measurements)
is available on Smartmi and on Elite if a compatible sensor answers at
startup. The presence of a gas sensor on Elite remains unconfirmed.

The controller compares eligible requests after applying the common speed cap.
At equal demand it retains the previous eligible winner. The dead band,
ramp and motor interlocks follow. A 0% request means the minimum running speed.
No observation can switch the purifier on. Manual, Favorite and Sleep
retain their original speed tables.

## 2. Continuous response

The [runtime](../../../mcu/crates/purifier-runtime/src/curve_run.rs) maintains a
[60-entry ring](../../../mcu/crates/purifier-core/src/mean.rs) in all modes. Every second it records the latest reading if it is younger than
three seconds, otherwise a gap. It caps readings at 1000 µg/m³ so a high
measurement still contributes. A valid mean needs 30 valid entries and
a latest reading younger than five seconds. These ages count from the last real frame. A reading held for
radio reporting during sensor sleep does not extend the curve lifetime. The mean is rounded half up
to tenths of a µg/m³. After a scheduling gap over ten seconds the tick
schedule restarts at the current time.

While the mean is unavailable, Auto uses the latest valid PM2.5 value
younger than five seconds. With neither input the fine-particle target
returns to the first anchor. The [curve](../../../mcu/crates/purifier-core/src/curve.rs)
interpolates in nominal RPM on all profiles.

### Custom response

The Home and Away Custom profile uses one [quintic Bézier](../../../mcu/crates/purifier-core/src/curve/bezier.rs)
for PM2.5. For `d = max(-10, offset)`, the control points have coordinates

- `X = [0, 20+d, 35+d, 55+d, 100+d, 150+d]` in µg/m³
- `Y = [0, 430, 680, 780, 930, 1230] / 1230` as fractions of the motor span

For an interior concentration `p`, solve `Bezier5(X,t) = p` by bisection,
then take `R = Bezier5(Y,t)^gamma`. The four inner points guide the shape.
Use zero at the origin and one from the last point onwards. Apply the
exponent once over the full response, including when it equals one.
At 35 µg/m³ and zero offset, exponents 0.60, 1.00 and 1.50 give
63.05%, 46.36% and 31.56% of the span, respectively.

Use `minRPM + round_half_up((maxRPM - minRPM) * R)` on the receiving
unit's calibrated Auto range, then apply the existing cap. The controller
uses that same function for fresh peer observations and the local input.
The gas and coarse floors, Sleep and motor ramp keep their own rules.

The companion selects Custom with `91:31` selector 2 only when `91:2`
advertises both 2 and 2048. The radio can advertise the supported Custom
formula in endpoint 1, cluster `0xFFF2FC00`, attribute 54. A value of 1
identifies the segmented mathematical response and 2 identifies Bézier.
Unknown capability remains null. Neither value confirms profile activation.

### Anchored response

Auto presets, the boot curve and Sleep use the following rule.
For a reading or mean between adjacent anchors, the position `t` is the fraction of
the segment already covered. The target before capping is
`y[i] + (y[i+1] - y[i]) * t^gamma`. At and beyond the last point the target
is `y[5]`. The controller rounds half up to the nearest RPM and applies
the integer cap. Rising linear segments use integer division. For other
segments the [fixed-point calculation](../../../mcu/crates/purifier-core/src/curve/gamma.rs)
represents 1 as 2³¹ (Q31) and uses 26 fractional bits of the exponent.
It needs no `libm`. The host test sweeps gamma × 100 from 60 through 200
at nine widths and checks monotonicity and a difference of at most 1 RPM
from a rounded floating-point reference on a 300–3000 RPM test span.

| Parameter | Range | Effect |
| --- | --- | --- |
| `gamma_x100` | 60…200 | 100 preserves the base response. Above 100 the rise comes later, within each anchored segment or across the whole Custom curve. |
| `offset` | −20…40 µg/m³ | Moves anchors 1–5 together, leaving the origin fixed. The first shifted anchor stays at or above 10. `91:30` returns the value as written. |
| `cap` | 0…5 | The selected anchor sets the highest speed. 5 allows the full range. The Auto cap applies to all Auto inputs. Sleep has its own cap. |

The initial Auto set is linear with zero offset and cap 5. Sleep starts
linear with zero offset and cap 0, so a curve in use initially keeps
Sleep at its minimum.

## 3. Activation

On every profile, mask `0x02` of `91:2` signals support. Field 5 of `91:30`
signals readiness once speeds are loaded. Each revision starts at zero.
An accepted `91:31` replaces one set until restart. A host restoring custom
parameters must compare revisions even while the default curve is active.

All OLED boards use [the same air bands](../../../mcu/crates/purifier-core/src/indicator.rs).
The default indicator takes the higher of the PM2.5 band (inclusive limits
20, 35, 55, 100 and 150 µg/m³) and any fresh coarse band. Hardware maps the
result to the available lamps. After a custom curve write the PM2.5 part
uses the mean when available and a fresh reading during warm-up. Its
three levels use hysteresis. The [filter account](filter-life.md) uses
only fresh local channels, regardless of curve settings.

## 4. Demand and ramp

The [control layer](../../../mcu/crates/purifier-core/src/demand_ramp.rs) uses the
first matching condition in this table.

| Condition | Requested speed |
| --- | --- |
| Supervisor inhibit, power off or an off/on transition since the previous pass, update hold | Zero |
| Manual or Favorite | Fixed mode demand |
| Auto or Sleep without calibration | Zero |
| Auto without a valid mean | Latest fresh reading or first anchor, with any coarse and gas floors and the cap |
| Sleep with default parameters or without a valid mean | First anchor |
| Active Auto or Sleep with a valid mean | Interpolated and capped target, with any coarse and gas floors in Auto |

The first three cases apply immediately. The remaining cases advance a ramp
every 100 ms. After a stop it starts at the first anchor. After ordinary
operation it starts from the previous request, bounded by the anchors and
the cap. A change of condition, mode or parameters sets the target immediately.
Within a condition the dead band is 1% of the span, rounded to the nearest
RPM, at least 1 RPM.

The ramp stores increments of 1/256 RPM. Nominal full-span times are 17.6 s upward
and 35.2 s downward, subject to a minimum movement of 1 RPM per tick. The
layer processes up to 64 overdue ticks in one pass. A pending OLED storage
load keeps demand at zero. The segment profiles start off and accept a
[live command during restore](../../drivers/storage/eeprom.md#3c-and-4-lite).
A 3H direct speed request at `10:8` overrides a
positive demand until the mode generation changes. The motor supervisor
still decides whether to apply the request. On 4 and 4 Pro the first 500 ms use the minimum speed. Filter identity affects diagnostics and accounting only.

## 5. MIIO extensions

The [service 91 reference](../../protocols/service-91/README.md) describes negotiation and
field encoding. Read `91:1` to enable extension reports. In `91:2` the mask
`0x02` indicates that the board has a curve.

| Address | Quoted CSV payload or result | Applicability |
| --- | --- | --- |
| `91:30` | `power,mode,mode_gen,last_mode_cause,active,auto_rev,auto_gamma,auto_offset,auto_cap,sleep_rev,sleep_gamma,sleep_offset,sleep_cap,pm25_avg_x10,curve_target,ramp_cmd` | All |
| `91:31` | `set,rev,gamma_x100,offset,cap` | All. Replace Auto (0 preset, 2 Custom) or Sleep (1) with a nonzero revision. |
| `91:32` | `mode,expect_gen,require_set,require_rev,start` | All. Switch context or start with a matching mode, generation and set revision. |
| `91:33` | `expect_gen,power,mode` | Shared conditional write, independent of curve activation. A dash omits a field. |

For `91:32`, a context change (`start=0`) requires power on and a current
mode of Auto or Sleep. It preserves the generation and records cause 1.
Starting (`start=1`) requires power off and increments the generation.
An accepted `91:33` applies power then mode and increments the generation
once. Both fields cannot be omitted. Smartmi, 3C and 4 Lite reject Manual.
Ordinary accepted power and mode requests also advance the 16-bit wrapping
generation, even when the value stays the same.

The [property](../../../mcu/crates/link-service/src/host_link/write_service91.rs) and
[numeric](../../../mcu/apps/purifier/src/miio/numeric/mod.rs) adapters use the
[same validator](../../../mcu/crates/link-service/src/curve_write.rs).
Unsupported operations return `-4003`, a bad value `-4005` and a stale
generation, revision or starting state `-4006`. On every profile, `91:32`
with `start=1` and `91:33` with `power=1` also return `-4006` while a
contact is open or a motor fault is latched.
Only OLED boards enter [update hold](../../protocols/miio/README.md#mcu-update-hold).

After negotiation, [`91:30` reports](../../../mcu/crates/miio-device/src/device/send.rs)
are triggered by changes in the first 13 fields and by each accepted
`91:31`. The last three fields travel with the report or can be read by GET.
A dash marks an unavailable mean. The target and ramp fields are zero
outside continuous operation. OLED extension reports are at least 200 ms
apart. Segment panels use the [numeric report schedule](../../protocols/miio/README.md#segment-panel-exchange).

## 6. Feedback and verification

The 3H reports measured RPM on `10:8` and the applied clock multiplied by
four on `10:9`. The [meter](../../../mcu/crates/purifier-core/src/rpm.rs) uses
one-second windows with 15 pulses per revolution. The controller monitors
rotation for faults and leaves the clock command open-loop, like v17.

- [Motor profile tests](../../../mcu/products/purifier/tests/control.rs) check every normalized target and coarse boundary.
- [Control tests](../../../mcu/crates/purifier-core/tests/curve/) compare the
  formula with a reference and exercise activation, ramp and mode changes.
- [Wire tests](../../../mcu/crates/link-service/tests/service91.rs) exercise accepted
  writes, default curves and stale generations.
- The [common test](../../../sim/cortexsim/tests/functions/curve.rs) compares the running curve
  with the formula on every OLED model. The [3H scenarios](../../../sim/cortexsim/tests/curve/curve_settings.rs)
  add reports, a restart and the speeds of the unit. [Nominal control tests](../../../mcu/apps/purifier/tests/replay.rs)
  exercise Elite and 4 Pro band selection separately.
- [Segment scenarios](../../../sim/cortexsim/tests/segmented/curve.rs) exercise
  both 3C profiles and 4 Lite, including revision checks, refusal to start
  with an open contact and a cap applied at the timer. These measurements
  describe the simulated motor command. Physical timing remains unverified.
