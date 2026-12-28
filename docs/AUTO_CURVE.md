# AutoCurve

All seven purifiers compute Auto demand locally. The first valid observation
can move the fan without a Wi-Fi processor, cloud connection or parameter write.
The 3C and 4 Lite run only in simulation. The five OLED models also expose
[service 91](MIIO_EXTENSIONS.md#5-curves-and-conditional-settings) for tuning.

The [OLED startup scenarios](../sim/cortexsim/tests/startup.rs) and
[segment panel scenarios](../sim/cortexsim/tests/segmented.rs) exercise
a local start with a silent radio. From power off, they press the power key,
wait 22 seconds after release at 74 µg/m³, check the calibrated timer output
and open the filter contact. The radio sends zero replies throughout.
The separate [UART comparison](../sim/comparison/README.md) includes a
responsive peer in both offline and cloud states.

## 1. Normal operation across products

The common PM2.5 anchors are 0, 20, 35, 55, 100 and 150 µg/m³.
The [motor profiles](../mcu/crates/profiles/src/lib.rs) supply these six
nominal RPM targets and the default Sleep speed.

| Profile | Auto targets in RPM | Sleep in RPM |
| --- | --- | ---: |
| 3H reference | 390, 770, 1300, 1600, 1900, 2150 | 390 |
| Elite | 470, 900, 1150, 1250, 1400, 1700 | 470 |
| 4 | 450, 900, 1050, 1250, 1500, 2000 | 450 |
| 4 Pro | 490, 860, 900, 1050, 1360, 1650 | 490 |
| Smartmi | 420, 640, 1250, 1410, 1700, 2150 | 420 |
| 3C, both revisions | 388, 848, 1248, 1600, 1700, 2000 | 388 |
| 4 Lite | 420, 520, 920, 1116, 1516, 1896 | 420 |

3H uses the unit's calibrated speeds. Its timer and curve telemetry retain
whole clock Hz, so 390 RPM becomes 97 Hz. Its stored air quality threshold
remains writable at `13:6` for factory MIIO reporting. Auto, default lamp
bands and filter wear use the shared limits.

A fresh [coarse index](DRIVER_PMS.md#h44-secondary-channel) can raise the Auto
target. Its inclusive limits are 8, 16, 24, 32 and 41. Each of the six bands
selects a minimum from the same row of speeds. For example, on Elite,
PM2.5 of 20 gives 900 RPM and an index of 39 raises that to 1400 RPM.
A validated dimensionless index supplies this minimum. A standalone PM10
mass reading cannot supply it. [Cooperative Auto](EXTERNAL_AIR.md#encoding)
can derive an index from a qualified PM10 and PM2.5 pair from one sensor.
Losing the local index removes the local contribution immediately. The
motor still ramps.

## 2. Continuous response

The [runtime](../mcu/crates/purifier-runtime/src/curve_run.rs) maintains a
[60-entry ring](../mcu/crates/purifier-core/src/mean.rs) in all modes. Every second it records the latest reading if it is younger than
three seconds, otherwise a gap. It caps readings at 1000 µg/m³ so a high
measurement still contributes. A valid mean needs 30 valid entries and
a latest reading younger than five seconds. These ages count from the last real frame. A reading held for
radio reporting during sensor sleep does not extend the curve lifetime. The mean is rounded half up
to tenths of a µg/m³. After a scheduling gap over ten seconds the tick
schedule restarts at the current time.

While the mean is unavailable, Auto uses the latest valid PM2.5 value
younger than five seconds. With neither input the fine-particle target
returns to the first anchor. The [curve](../mcu/crates/purifier-core/src/curve.rs)
interpolates in whole clock Hz on 3H and nominal RPM elsewhere.

For a reading or mean between adjacent anchors, the position `t` is the fraction of
the segment already covered. The target before capping is
`y[i] + (y[i+1] - y[i]) * t^gamma`. At and beyond the last point the target
is `y[5]`. The cap applies before rounding half up to whole units.

| Parameter | Range | Effect |
| --- | --- | --- |
| `gamma_x100` | 60…200 | 100 gives a straight line. Above 100 the rise comes later within each segment. |
| `offset` | −20…40 µg/m³ | Moves anchors 1–5 together, leaving the origin fixed. The first shifted anchor stays at or above 10. `91:30` returns the value as written. |
| `cap` | 0…5 | Highest speed: that of the chosen anchor. 5 allows the full range. Nothing in Auto or Sleep goes above it, coarse particles included. |

The initial Auto set is linear with zero offset and cap 5. Sleep starts
linear with zero offset and cap 0, so a curve in use initially keeps
Sleep at its minimum.

## 3. Activation

On OLED models, mask `0x02` of `91:2` signals support. Field 5 of `91:30`
signals readiness once speeds are loaded. Each revision starts at zero.
An accepted `91:31` replaces one set until restart. A host restoring custom
parameters must compare revisions even while the default curve is active.

All OLED boards use [the same air bands](../mcu/crates/purifier-core/src/indicator.rs).
The default indicator takes the higher of the PM2.5 band (inclusive limits
20, 35, 55, 100 and 150 µg/m³) and any fresh coarse band. Hardware maps the
result to the available lamps. After a custom curve write the PM2.5 part
uses the mean when available and a fresh reading during warm-up. Its
three levels use hysteresis. The [filter account](FILTER_LIFE.md) uses
only fresh local channels, regardless of curve settings.

## 4. Demand and ramp

The [control layer](../mcu/crates/purifier-core/src/demand_ramp.rs) uses the
first matching condition in this table.

| Condition | Requested speed |
| --- | --- |
| Supervisor inhibit, power off or an off/on transition since the previous pass, update hold | Zero |
| Manual or Favorite | Fixed mode demand |
| Auto or Sleep without calibration | Zero |
| Auto without a valid mean | Latest fresh reading or first anchor, with the coarse floor and cap |
| Sleep with default parameters or without a valid mean | First anchor |
| Active Auto or Sleep with a valid mean | Interpolated and capped target, with the coarse floor in Auto |

The first three cases apply immediately. The remaining cases advance a ramp
every 100 ms. After a stop it starts at the first anchor. After ordinary
operation it starts from the previous request, bounded by the anchors and
the cap. A change of condition, mode or parameters sets the target immediately.
Within a condition the dead band is 1% of the span, rounded to the nearest
unit, at least one.

The ramp stores 1/256 of a unit. Nominal full-span times are 17.6 s upward
and 35.2 s downward, subject to a minimum movement of one unit per tick. The
layer processes up to 64 overdue ticks in one pass. A pending storage load
keeps demand at zero. A 3H direct speed request at `10:8` overrides a
positive demand until the mode generation changes. The motor supervisor
still decides whether to apply the request. On 4 and 4 Pro the first 500 ms use the minimum speed. Filter identity affects diagnostics and accounting only.

## 5. MIIO extensions on OLED models

The [service 91 reference](MIIO_EXTENSIONS.md) describes negotiation and
field encoding. Read `91:1` to enable extension reports. In `91:2` the mask
`0x02` indicates that the board has a curve.

| Address | Quoted CSV payload or result | Applicability |
| --- | --- | --- |
| `91:30` | `power,mode,mode_gen,last_mode_cause,active,auto_rev,auto_gamma,auto_offset,auto_cap,sleep_rev,sleep_gamma,sleep_offset,sleep_cap,pm25_avg_x10,curve_target,ramp_cmd` | All |
| `91:31` | `set,rev,gamma_x100,offset,cap` | All. Replace Auto (0) or Sleep (1) with a nonzero revision. |
| `91:32` | `mode,expect_gen,require_set,require_rev,start` | All. Switch context or start with a matching mode, generation and set revision. |
| `91:33` | `expect_gen,power,mode` | Shared conditional write, independent of curve activation. A dash omits a field. |

For `91:32`, a context change (`start=0`) requires power on and a current
mode of Auto or Sleep. It preserves the generation and records cause 1.
Starting (`start=1`) requires power off and increments the generation.
An accepted `91:33` applies power then mode and increments the generation
once. Both fields cannot be omitted. Smartmi has no Manual mode.
Ordinary accepted power and mode requests also advance the 16-bit wrapping
generation, even when the value stays the same.

The [link adapter](../mcu/crates/link-service/src/host_link/write_service91.rs) returns `-4003`
for unsupported operations. A bad value returns `-4005` and a stale generation, revision or
starting state returns `-4006`. During `down update_fw` the device is silent.

After negotiation, [`91:30` reports](../mcu/crates/miio-device/src/device/send.rs)
are triggered by changes in the first 13 fields and by each accepted
`91:31`. The last three fields travel with the report or can be read by GET.
A dash marks an unavailable mean. The target and ramp fields are zero
outside continuous operation. Extension reports are at least 200 ms apart.

## 6. Feedback and verification

The 3H reports measured RPM on `10:8` and the applied clock multiplied by
four on `10:9`. The [meter](../mcu/crates/purifier-core/src/rpm.rs) uses
one-second windows with 15 pulses per revolution. The controller monitors
rotation for faults and leaves the clock command open-loop, like v17.

- [Control tests](../mcu/crates/purifier-core/tests/curve/) compare the
  formula with a reference and exercise activation, ramp and mode changes.
- [Wire tests](../mcu/crates/link-service/tests/service91.rs) exercise accepted
  writes, default curves and stale generations.
- The [common test](../sim/cortexsim/tests/functions/curve.rs) compares the running curve
  with the formula on every OLED model. The [3H scenarios](../sim/cortexsim/tests/curve/curve_settings.rs)
  add reports, a restart and the speeds of the unit. [Nominal control tests](../mcu/apps/purifier/tests/replay.rs)
  exercise Elite and 4 Pro band selection separately.
