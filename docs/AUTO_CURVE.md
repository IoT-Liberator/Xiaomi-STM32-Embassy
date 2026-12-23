# AutoCurve and stepped fan control

**AutoCurve is a 3H extension demonstrated in the simulator.** It calculates a
continuous speed target from a one-minute PM2.5 mean. Auto and Sleep each have
their own response shape and speed cap. The default 3H build keeps the six
Auto steps and fixed Sleep speed because
[`CURVE_QUALIFIED`](../mcu/boards/board-3h/src/lib.rs) is false. The
`sim-curve-forced` build exercises the continuous path with synthetic anchors.
The four other [profiles](PURIFIER_PROFILES.md) use stepped Auto control.

## 1. Normal operation across products

PM2.5 limits are inclusive upper bounds in µg/m³. Five limits separate six
bands. The values in a row are in increasing band order, before interlocks
and transition timing. The 3H board commands its fan in clock Hz. The other
boards request nominal RPM and convert to timer settings at the board boundary.

| Profile | PM2.5 limits | Auto commands | Sleep | Additional policy |
| --- | --- | --- | ---: | --- |
| 3H reference | 35, 75, 115, 150, 250 | 97, 192, 325, 400, 475, 537 Hz | 97 Hz | Per-unit threshold and speeds from EEPROM |
| Elite | 20, 35, 55, 100, 150 | 470, 900, 1150, 1250, 1400, 1700 RPM | 470 RPM | Coarse index, 5001 ms hold |
| 4 | 20, 35, 55, 100, 150 | 450, 900, 1050, 1250, 1500, 2000 RPM | 450 RPM | Falling margin of 8 µg/m³ |
| 4 Pro | 20, 35, 55, 100, 150 | 490, 860, 900, 1050, 1360, 1650 RPM | 490 RPM | Coarse index |
| Smartmi | 20, 35, 40, 55, 150 | 420, 640, 1250, 1410, 1700, 2150 RPM | 420 RPM | PM2.5 only |

Elite and 4 Pro take the higher available band from PM2.5 and a
[unitless coarse index](DRIVER_PMS.md#h44-secondary-channel) with limits
8, 16, 24, 32 and 41. Elite holds the previous band until 5001 ms have
elapsed since it last matched. For example, PM2.5 of 20 and index 39 give
band 4, with a nominal Elite target of 1400 RPM. The air-quality property
can change before the speed does.

With no fresh observation, normal Auto falls back to the profile's sleep
speed. The [4 and 4 Pro application](../mcu/apps/app-purifier/src/lib.rs)
also starts at that speed for 500 ms. The [nominal profiles](../mcu/crates/profiles/src/lib.rs)
and [band selector](../mcu/crates/purifier-core/src/profile.rs) define these
policies. Timing on the 4 family remains provisional. The 3H reference table
uses the current PM2.5 value without the stock averaging delay. Its dedicated
simulation table uses different speeds and a falling margin of 5 µg/m³.

## 2. Continuous response on 3H

The [3H runtime](../mcu/crates/purifier-runtime/src/lib.rs) maintains a
[60-entry ring](../mcu/crates/purifier-core/src/mean.rs) even with AutoCurve
inactive. Every second it records the latest reading if it is younger than
three seconds, otherwise a gap. It caps readings at 1000 µg/m³ so a high
measurement still contributes. A valid mean needs 30 valid entries and
a latest reading younger than five seconds. The result is rounded half up
to tenths of a µg/m³. After a scheduling gap over ten seconds the tick
schedule restarts at the current time.

The [curve](../mcu/crates/purifier-core/src/curve.rs) joins six anchors.
Their default PM2.5 coordinates are `[0, 35, 75, 115, 150, 250]`. A valid
EEPROM threshold in 36…114 replaces 75. Their speed coordinates are the
six stored level speeds divided by four, rounded down to whole Hz.

For a mean between adjacent anchors, the position `t` is the fraction of
the segment already covered. The target before capping is
`y[i] + (y[i+1] - y[i]) * t^gamma`. At and beyond the last point the target
is `y[5]`. The cap applies before rounding half up to whole Hz.

| Parameter | Range | Effect |
| --- | --- | --- |
| `gamma_x100` | 60…200 | 100 gives a straight line. Above 100 the rise comes later within each segment. |
| `offset` | −20…40 µg/m³ | Moves anchors 1–5 together, leaving the origin fixed. The first shifted anchor must be at least 10 and all coordinates must increase. |
| `cap` | 0…5 | Limits the target to the chosen anchor's speed. 5 allows the full range. |

The initial Auto set is linear with zero offset and cap 5. Sleep starts
linear with zero offset and cap 0, so even an active curve initially keeps
Sleep at its minimum. Sets and revisions live in RAM.

## 3. Activation

The [3H settings adapter](../mcu/apps/app-3h/src/control/mb3.rs) checks
the [EEPROM](DRIVER_EEPROM.md), the speed table and board qualification.
All six converted speeds must be within motor limits, nondecreasing and
start at the board sleep speed. A setting change can refresh the anchors.
The synthetic simulation build supplies a threshold of 75 and six evenly
spaced clock commands for this check.

The [indicator](../mcu/crates/purifier-core/src/indicator.rs) uses the mean
when active and available, a fresh reading during warm-up, and no value
on sensor silence. With the curve inactive it follows the current PM2.5
band. The [filter account](FILTER_LIFE.md) always uses the current reading.

## 4. Demand and ramp

The [3H control layer](../mcu/crates/purifier-core/src/layer.rs) uses the
first matching condition in this table.

| Condition | Requested clock |
| --- | --- |
| Supervisor inhibit, power off or an off/on transition since the previous pass, update hold | Zero |
| Manual or Favorite, or AutoCurve inactive | Normal demand |
| Active Auto without a valid mean | Auto fallback limited by the cap |
| Active Sleep without a valid mean | First anchor |
| Active Auto or Sleep with a valid mean | Interpolated and capped target |

The first two cases apply immediately. The remaining cases advance a ramp
every 100 ms. After a stop it starts at the first anchor. After ordinary
operation it starts from the previous request, bounded by the anchors and
the cap. A change of condition, mode or parameters sets the target immediately.
Within a condition the dead band is 1% of the span, rounded to the nearest
Hz with a 1 Hz minimum.

The ramp stores 1/256 Hz steps. Nominal full-span times are 17.6 s upward
and 35.2 s downward, subject to a minimum movement of 1 Hz per tick. The
layer processes up to 64 overdue ticks in one pass. A pending storage load
keeps demand at zero. A 3H direct speed request at `10:8` overrides a
positive demand until the mode generation changes. The motor supervisor
still decides whether to apply the request.

## 5. MIIO extensions

The [service 91 reference](MIIO_EXTENSIONS.md) describes negotiation and
field encoding. Read `91:1` to enable extension reports. In `91:2` the mask
`0x02` indicates an active curve. The presence of a state record alone
does not imply that continuous control is available.

| Address | Quoted CSV payload or result | Applicability |
| --- | --- | --- |
| `91:30` | `power,mode,mode_gen,last_mode_cause,active,auto_rev,auto_gamma,auto_offset,auto_cap,sleep_rev,sleep_gamma,sleep_offset,sleep_cap,pm25_avg_x10,curve_target,ramp_cmd` | 3H including inactive state |
| `91:31` | `set,rev,gamma_x100,offset,cap` | Active 3H. Replace Auto (0) or Sleep (1) with a nonzero revision. |
| `91:32` | `mode,expect_gen,require_set,require_rev,start` | Active 3H. Switch context or start with a matching mode, generation and set revision. |
| `91:33` | `expect_gen,power,mode` | Shared conditional setter independent of curve activation. A dash omits a field. Only 3H publishes the generation through `91:30`. |

For `91:32`, a context change (`start=0`) requires power on and a current
mode of Auto or Sleep. It preserves the generation and records cause 1.
Starting (`start=1`) requires power off and increments the generation.
An accepted `91:33` applies power then mode and increments the generation
once. Both fields cannot be omitted. Smartmi has no Manual mode.
Ordinary accepted power and mode requests also advance the 16-bit wrapping
generation, even when the value stays the same.

The [link adapter](../mcu/crates/link-service/src/front.rs) returns `-4003`
for unsupported operations, including well-formed `91:31` and `91:32` when
inactive. A bad value returns `-4005` and a stale generation, revision or
starting state returns `-4006`. During `down update_fw` the device is silent.

After negotiation, [`91:30` reports](../mcu/crates/miio-device/src/lib.rs)
are triggered by changes in the first 13 fields and by each accepted
`91:31`. The last three fields travel with the report or can be read by GET.
A dash marks an unavailable mean. The target and ramp fields are zero
outside continuous operation. Extension reports are at least 200 ms apart.

## 6. Feedback and verification

The 3H reports measured RPM on `10:8` and the applied clock multiplied by
four on `10:9`. The [meter](../mcu/crates/purifier-core/src/rpm.rs) uses
one-second windows with 15 pulses per revolution. The controller monitors
rotation for faults and leaves the clock command open-loop, like v17
(`0x0800CC84`, `0x0800CD26`).

- [Control tests](../mcu/crates/purifier-core/tests/curve.rs) compare the
  formula with a reference and exercise activation, ramp and mode changes.
- [Wire tests](../mcu/crates/link-service/tests/ext16.rs) exercise accepted
  writes, inactive curves and stale generations.
- [3H simulation scenario](../sim/cortexsim/tests/curve.rs) checks the active
  simulation path. [Nominal control tests](../mcu/apps/app-purifier/tests/replay.rs)
  exercise Elite and 4 Pro band selection separately.
