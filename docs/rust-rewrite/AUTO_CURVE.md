# Auto and Sleep as continuous curves (MCU part)

Status: implemented behind `curve_active`, which is **false on every board** until a bench qualification
table exists (`board_3h::CURVE_QUALIFIED`). With the curve inactive the motor demand is exactly today's:
Auto keeps the six stock PM2.5 bands and Sleep its fixed speed. What runs today is the mean, the
precedence table with its rows 1–5, the service 91 messages (§5) and the records. The curve rows 6–8 are tested
on the host only.

The specification is "Auto-curve v5.1" (§2–§4 are the MCU's). This page says where each part lives and
what the MCU chose where the specification leaves room.

## 1. Where things are

| Specification | Code |
|---|---|
| §2 one-minute PM2.5 mean | `purifier_core::mean::Pm25Mean` |
| §3.1 anchors and activation | `purifier_core::curve::{anchor_x, curve_active, Activation}` |
| §3.2–§3.4 formula, offset, cap | `purifier_core::curve::{command, CurveParams::shifted, cap_hz}` |
| §3.5 sets in RAM, §3.9 mode generation | `purifier_core::Controller` (`set_curve`, `set_mode_if`, `set_if_gen`, `mode_gen`) |
| §3.6 precedence, dead band, ramp | `purifier_core::layer::Layer` |
| §3.7 AQI LED and bar | `purifier_core::indicator::{Bands, indicator_input}` |
| §3.10 motor telemetry | `purifier_core::rpm::RpmMeter`, supervisor task in `app-3h/src/main.rs` |
| §4 messages (now service 91, §5 here) | `link_service` (`curve_state`, `front` service 91 writes), `miio-device` (91:30 report) |
| §4.4 MIIO saturation | `miio-device`: PM2.5 above 600 goes out as 600 with success to a stock host, up to 1000 to an extended one |

## 2. The mean

One entry per second, 60 entries. An entry is the latest reading when it is younger than 3 s, otherwise
empty; a reading above 1000 µg/m³ counts as 1000. The sensor reports up to about 2300 in dense smoke, and the
bench showed that treating such readings as gaps left Auto at the sleep speed in the worst air. The mean needs 30 valid entries and a valid reading younger than 5 s; it is in
tenths, rounded half up. The control task ticks the ring from its own deadline; after a gap of more than
10 s the schedule restarts from now instead of filling the ring with empty entries in one pass.

## 3. Activation

`curve_active` holds only with a recognised EEPROM, a validated speed table, a bench qualification for the
board, and six stored level speeds (EEPROM rpm, divided by 4 into fan-clock Hz) that fit the motor range, never fall and start at the sleep speed. The
EEPROM is read after start-up, so the controller boots with the curve inactive and the stock anchor
`x₂ = 75`; when the read-out finishes the control task sets the anchors once (`nv::curve_words`): `x₂` is
the stored "good" threshold when it lies in 36–114, else 75.

## 4. Precedence (§3.6)

The control task runs the layer on every pass, after today's demand (`legacy_hz`) is computed:

| Row | MCU input |
|---|---|
| 1 inhibit | the supervisor's current level **or** sticky flag of: latched fault, door open, stall backoff (`status::take`) |
| 2 power off | `Controller::take_power_dip`: off now, or switched off and on again since the previous pass |
| 3 update hold | `Front::update_hold` |
| 4–5 | `Controller::current_set` and `anchor_y` |
| 6–8 | the mean and the active set |

The supervisor still applies its own door, stall and latch rules after the layer; row 1 only makes a ramp
start again from `y₀` after such a stop. A door that is not yet known (`Door::Unknown`, start-up only) is not
row 1: the layer starts as after an inhibit anyway.

Ramp and dead band are provisional constants in `layer.rs`: up over the whole span in 17.6 s, down in
35.2 s, at least one unit per 100 ms tick; dead band one hundredth of the span, at least one unit. The ramp
accumulates in 1/256 units so that a small span still moves. Rows 6–8 add a 100 ms wake-up to the control
task; while the curve is inactive the layer adds none.

## 5. Messages

On the wire these are the service 91 properties of [MIIO_EXTENSIONS.md](../MIIO_EXTENSIONS.md) §5:
91:31 is `SetCurve`, 91:32 `SetModeIf`, 91:33 `SetIfGen` and 91:30 `CurveState` (a GET of 91:30 is
`GetCurveState`). The result codes: `OutOfRange` is -4005, `Unsupported` -4003, `Stale` -4006, and
the update hold answers as any write during it.

Field order is normative:

```rust
enum CurveSet { Auto = 0, Sleep = 1 }
struct CurveParams { gamma_x100: u16, offset: i8, cap: u8 }   // 60..=200, -20..=40, 0..=5 (5 = no cap)
struct CurveSetState { rev: u16, params: CurveParams }

SetCurve      { set: CurveSet, rev: u16, params: CurveParams }                               // 91:31
SetModeIf     { mode: Mode, expect_gen: u16, require_set: CurveSet, require_rev: u16, start: bool } // 91:32
SetIfGen      { expect_gen: u16, power: Option<bool>, mode: Option<Mode> }                   // 91:33
CurveState    { power: bool, mode: Mode, mode_gen: u16, last_mode_cause: u8, curve_active: bool,
                auto: CurveSetState, sleep: CurveSetState,
                pm25_avg_x10: Option<u16>, curve_target: u16, ramp_cmd: u16 }                 // 91:30
```

Checks run in the order given; the first failure decides.

- `SetCurve`: `rev = 0` or a parameter out of range → `OutOfRange`; curve inactive → `Unsupported`;
  otherwise the set is replaced atomically and 91:30 is reported, even for an identical set.
- `SetModeIf`: a pair other than (Auto, Auto) or (Sleep, Sleep), or `require_rev = 0` → `OutOfRange`;
  curve inactive → `Unsupported`; `mode_gen ≠ expect_gen` or the set's `rev ≠ require_rev` → `Stale`;
  with `start = false` also power off or a current mode other than Auto or Sleep → `Stale`; with
  `start = true` also power on → `Stale`. Accepted with `start = false`: the mode changes and `mode_gen`
  does not (`last_mode_cause = 1`). With `start = true`: mode and power on, `mode_gen` + 1.
- `SetIfGen`: both fields absent → `OutOfRange`; `mode_gen ≠ expect_gen` → `Stale`; then the checks of
  a power and a mode write. Accepted: power, then mode, `mode_gen` + 1; does not need an active curve.
- Every accepted write of 2:2 (power) and 2:5 (mode) also adds 1 to `mode_gen` (wrapping); a mode
  write while off keeps the mode and stays off.

`curve_target` and `ramp_cmd` are 0 outside the curve rows (§4).

## 6. Records

91:30 is reported (`properties_changed`, a line of its own) only while the host has probed service
16 and the curve is active: when a field other than `pm25_avg_x10`, `curve_target` and `ramp_cmd`
changes and after every accepted 91:31, never closer than 200 ms; the three running values go out
with it and are read by GET otherwise. The motor speed is 10:8 (measured) and 10:9 (target). Its
rpm is measured over one-second windows from the tach pulses the
supervisor already counts, in the v17 speed scale: four times the FG pulse rate, as v17 computes
`Motor1_Speed` (`board_3h::TACH_PULSES_PER_REV` = 15). The target is the applied clock in the same
scale, four times its frequency, like the EEPROM setpoints.

v17 runs the fan open loop, and so do we: its 500 ms motor timer (`0x0800CBE8`) writes the clock as the
setpoint rpm divided by four (`0x0800CD26`) only when the setpoint changes, and uses the measured speed
only for its no-rotation fault (`0x0800CC84`: no pulses over a window with a setpoint above 100). The
measured speed never corrects the clock.

PM2.5 3:6 carries readings up to 1000 µg/m³ to a host that probed service 91, and up to 600 (stock)
to any other (§4.4).

## 7. Tests

- `purifier-core/tests/curve.rs`: the mean, the formula against a floating-point reference for every γ and
  offset, activation, the precedence rows, dead band and ramp, LED and bar bands, the command checks of
  `SetCurve`, `SetModeIf` and `SetIfGen` in their order.
- `link-service/tests/ext16.rs`: the 91:31–91:33 writes with their codes, -4003 with the curve
  inactive, the 91:30 report after an accepted 91:31.
- Renode: the whole suite runs with the layer in the loop and the curve inactive, which checks that the
  stock behaviour is unchanged; `curve.robot` runs on the `sim-curve-forced` build (a synthetic EEPROM
  and a qualified board, simulation only) and drives 91:30 and 91:31 over MIIO.

## 8. Open

- Bench qualification table and the final ramp and dead band values.
- A door that is not known yet could be made row 1 explicitly if the bench shows a case where it matters.
