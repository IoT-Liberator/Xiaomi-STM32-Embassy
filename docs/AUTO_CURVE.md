# AutoCurve and stepped fan control

**AutoCurve** calculates a continuous speed target from a one-minute PM2.5 mean,
on all five models. Auto and Sleep each have their own response shape and speed
cap. It runs from the first parameters that the host writes. Until then, and with
the original Wi-Fi processor throughout operation, Auto uses the stock bands
and Sleep its fixed speed. On the 3H, an intermediate speed in the lowest
band gives seven possible Auto speeds for six curve anchors. The host writes
the parameters to RAM again after each controller restart.

## 1. Normal operation across products

The five PM2.5 limits in µg/m³ separate six bands. Each limit belongs
to the lower band. For motor demand, 4 and 4 Pro select the highest band
already at 150. The commands below are in increasing band order, before
interlocks and transition timing. The 3H board commands its fan in clock Hz. The other
boards request nominal RPM and convert to timer settings at the board boundary.

| Profile | PM2.5 limits | Auto commands | Sleep | Additional policy |
| --- | --- | --- | ---: | --- |
| 3H reference | 35, 75, 115, 150, 250 | 97, 192, 325, 400, 475, 537 Hz | 97 Hz | Second limit and speeds from the EEPROM, 165 Hz from 21, [one step early near a limit](#3h-and-4-near-a-limit) |
| Elite | 20, 35, 55, 100, 150 | 470, 900, 1150, 1250, 1400, 1700 RPM | 470 RPM | Coarse index, 5 s hold |
| 4 | 20, 35, 55, 100, 150 | 450, 900, 1050, 1250, 1500, 2000 RPM | 450 RPM | [One step early near a limit](#3h-and-4-near-a-limit) |
| 4 Pro | 20, 35, 55, 100, 150 | 490, 860, 900, 1050, 1360, 1650 RPM | 490 RPM | Coarse index, highest speed from 150 |
| Smartmi | 20, 35, 40, 55, 150 | 420, 640, 1250, 1410, 1700, 2150 RPM | 420 RPM | PM2.5 only |

Elite and 4 Pro take the higher available band from PM2.5 and a
[unitless coarse index](DRIVER_PMS.md#h44-secondary-channel) with limits
8, 16, 24, 32 and 41. Elite measures its 5001 ms hold from the last
sensor frame that confirmed the active band. A frame that changes the band
does not confirm it. Until another frame matches, the fan can reverse on
the very next frame. UART traffic and retained readings during sensor wakeup
cannot extend the hold. For example, PM2.5 of 20 and index 39 give
band 4, with a nominal Elite target of 1400 RPM. The air-quality property
can change before the speed does.

4 Pro and Smartmi sample the available readings every 2000 and 1500 ms
respectively. These are nominal control intervals. In CortexSim, alternating
PM2.5 between 6 and 170 after each fan clock change, with one H44 sensor
frame per second, produced steady intervals of 2 s on the original 4 Pro
and about 1.5 s on the original Smartmi. The first changes took different
times. With four frames per second the original 4 Pro also showed 4 s
intervals. The fixed interval models the one-frame-per-second case.
These are simulated observations, with unmodelled peripheral accesses on
both boards. Device timing still needs a bench comparison.

### 3H and 4 near a limit

The 3H and the 4 end a change of speed one step early while PM2.5 is within 7 µg/m³
of a limit, on the way up and down. On the 4, 60 brings the third step from the
lowest one and the fifth from the highest. While the speed fits the air they look
every ten seconds, and one step short of it at each reading.

- On **3H**, PM2.5 from 11 to 20 retains any previous speed. A reading of 10
  or less returns to the lowest speed. From 21 to 35 the fan uses the
  intermediate 165 Hz step. Rising from clean air straight to 36–42 or the
  last 7 µg/m³ below the second limit (including that limit) leaves the fan
  at its lowest speed. With the default limit of 75 these ranges are 36–42
  and 68–75. A rise to 76–82 selects 192 Hz. The second limit and the table
  speeds are unit settings.
- On **4**, readings from 17 to 20 retain any previous speed. A reading of
  16 or less returns to the lowest speed. From 150 the band is the highest.

The [profile tests](../mcu/crates/profiles/tests/control.rs) cover the
timing boundaries and reversals. The [firmware scenarios](../sim/cortexsim/tests/curve.rs)
compare the settled fan clock to original firmware observations for all
five models, including two settings memories on 3H.

With no fresh observation, normal Auto falls back to the profile's sleep
speed. The [4 and 4 Pro application](../mcu/apps/purifier/src/lib.rs)
also starts at that speed for 500 ms. The [nominal profiles](../mcu/crates/profiles/src/lib.rs)
and [band selector](../mcu/crates/purifier-core/src/profile.rs) define these
policies.

## 2. Continuous response

The [runtime](../mcu/crates/purifier-runtime/src/curve_run.rs) maintains a
[60-entry ring](../mcu/crates/purifier-core/src/mean.rs) even with AutoCurve
not in use. Every second it records the latest reading if it is younger than
three seconds, otherwise a gap. It caps readings at 1000 µg/m³ so a high
measurement still contributes. A valid mean needs 30 valid entries and
a latest reading younger than five seconds. These ages count from the
[last submission](DRIVER_PMS.md#frame-and-freshness). A reading retained
during sensor sleep can represent an older frame. The mean is rounded half up
to tenths of a µg/m³. After a scheduling gap over ten seconds the tick
schedule restarts at the current time.

The [curve](../mcu/crates/purifier-core/src/curve.rs) joins six anchors from the
table above: PM2.5 of 0 and the five limits, with the six Auto commands. All
speeds are in the unit of the board, whole Hz of the fan clock on the 3H and RPM
on the others. The 3H takes its second limit and its speeds from the EEPROM, if
they are valid. A change there moves the anchors of a running curve.

For a mean between adjacent anchors, the position `t` is the fraction of
the segment already covered. The target before capping is
`y[i] + (y[i+1] - y[i]) * t^gamma`. At and beyond the last point the target
is `y[5]`. The cap applies before rounding half up to whole units.

| Parameter | Range | Effect |
| --- | --- | --- |
| `gamma_x100` | 60…200 | 100 gives a straight line. Above 100 the rise comes later within each segment. |
| `offset` | −20…40 µg/m³ | Moves anchors 1–5 together, leaving the origin fixed. It takes the first anchor to 10 at the lowest: the models differ in their first limit, the choices do not. `91:30` returns the value as written. |
| `cap` | 0…5 | Highest speed: that of the chosen anchor. 5 allows the full range. Nothing in Auto or Sleep goes above it, coarse particles included. |

The initial Auto set is linear with zero offset and cap 5. Sleep starts
linear with zero offset and cap 0, so a curve in use initially keeps
Sleep at its minimum.

On Elite and 4 Pro, Auto also does not go below the speed for the band of the
[coarse index](DRIVER_PMS.md#h44-secondary-channel), up to the cap.

## 3. Activation

Bit 2 of `91:2` is set from the first answer on: the board has a curve. The first
accepted `91:31` puts it in use, for both modes, and field 5 of `91:30` changes to
1 in a report. A restart of the controller sets it back to 0.

The [indicator](../mcu/crates/purifier-core/src/indicator.rs) of the 3H uses the mean
when the curve is in use and the mean available, a fresh reading during warm-up, and no value
on sensor silence. Without the curve it follows the current PM2.5
band. The [filter account](FILTER_LIFE.md) always uses the current reading.

## 4. Demand and ramp

The [control layer](../mcu/crates/purifier-core/src/demand_ramp.rs) uses the
first matching condition in this table.

| Condition | Requested speed |
| --- | --- |
| Supervisor inhibit, power off or an off/on transition since the previous pass, update hold | Zero |
| Manual or Favorite, or AutoCurve not in use | Normal demand |
| Active Auto without a valid mean | Auto fallback limited by the cap |
| Active Sleep without a valid mean | First anchor |
| Active Auto or Sleep with a valid mean | Interpolated and capped target |

The first two cases apply immediately. The remaining cases advance a ramp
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
still decides whether to apply the request. On the 4 and 4 Pro the limits of a
start and of a missing filter tag apply behind the curve.

## 5. MIIO extensions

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
  writes, inactive curves and stale generations.
- The [common test](../sim/cortexsim/tests/functions/curve.rs) compares the running curve
  with the formula on every OLED model. The [3H scenarios](../sim/cortexsim/tests/curve/curve_settings.rs)
  add reports, a restart and the speeds of the unit. [Nominal control tests](../mcu/apps/purifier/tests/replay.rs)
  exercise Elite and 4 Pro band selection separately.
